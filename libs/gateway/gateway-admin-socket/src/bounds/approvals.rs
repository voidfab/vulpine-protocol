//! The Approvals section's closed words.

/// Which rule of the unlock precedence decided how a
/// hazard verb (the lock's `unlock`) is confirmed. First match wins:
///
/// | # | key enrolled | lockdown | recently locked | Glyph card | rule | confirmed by |
/// |---|---|---|---|---|---|---|
/// | 1 | no  | any | any | any | `no_key` | the spoken confirmation, as before |
/// | 2 | yes | yes | any | any | `lockdown` | the signature only |
/// | 3 | yes | no  | yes | any | `recently_locked` | a spoken yes |
/// | 4 | yes | no  | no  | yes | `glyph_card` | the signature only (the Glyph card's tap signs it on that Mac) |
/// | 5 | yes | no  | no  | no  | `signed_default` | the signature only |
///
/// Lockdown is read first; outside it a
/// spoken yes alone never unlocks with a key enrolled unless this gateway
/// locked that same lock in the last ten minutes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnlockRule {
    NoKey,
    Lockdown,
    RecentlyLocked,
    GlyphCard,
    SignedDefault,
}

impl UnlockRule {
    /// The trace word.
    pub fn as_str(self) -> &'static str {
        match self {
            UnlockRule::NoKey => "no_key",
            UnlockRule::Lockdown => "lockdown",
            UnlockRule::RecentlyLocked => "recently_locked",
            UnlockRule::GlyphCard => "glyph_card",
            UnlockRule::SignedDefault => "signed_default",
        }
    }

    /// Is `word` one of the rules' trace words? The Admin
    /// socket's validator refuses an approval row whose rule is not.
    pub fn is_word(word: &str) -> bool {
        [
            UnlockRule::NoKey,
            UnlockRule::Lockdown,
            UnlockRule::RecentlyLocked,
            UnlockRule::GlyphCard,
            UnlockRule::SignedDefault,
        ]
        .iter()
        .any(|rule| rule.as_str() == word)
    }

    /// Does this rule put the verb on the signed-only path?
    pub fn signed(self) -> bool {
        matches!(
            self,
            UnlockRule::Lockdown | UnlockRule::GlyphCard | UnlockRule::SignedDefault
        )
    }
}

/// The rule word a signed-only permission answer carries (the
/// Admin's `rule`); its hazard class is H3 ([`hazard_class`]).
pub const PERMISSION_ANSWER_RULE: &str = "permission_answer";

/// The hazard class a signed-path rule word names: H1 the lock (the unlock precedence,
/// [`UnlockRule`]), H3 an agent permission answer;
/// `None` for any other word.
pub fn hazard_class(rule: &str) -> Option<&'static str> {
    if rule == PERMISSION_ANSWER_RULE {
        Some("H3")
    } else if UnlockRule::is_word(rule) {
        Some("H1")
    } else {
        None
    }
}

/// Is `word` a rule a signed-only request may carry? The Admin
/// socket's validator refuses an approvals row whose rule is not.
pub fn is_signed_rule_word(word: &str) -> bool {
    hazard_class(word).is_some()
}

/// The prefix of a STANDING DISPATCH entry in the policy file's `auto` list —
/// `agent:dispatch:the docs checkout on the desk Mac`. A closed shape:
/// no approval-socket request can carry the `dispatch` kind, so the entry
/// only ever answers a `pi_herdr_dispatch` prepare or pipeline whose typed
/// ask the gateway fingerprinted itself ([`ApprovalPolicy::standing_dispatch_for`]);
/// it is matched exactly (no `*`), and a remove (a delete) is never covered.
pub const DISPATCH_SHAPE_PREFIX: &str = "agent:dispatch:";

/// The closed words a refusal is listed under in the
/// Admin's Approvals section. `not_pinned` is a
/// committed file whose sha256 the operator has not pinned while the
/// `trusted_repo_policies` opt-in is on.
pub const REFUSAL_WORDS: [&str; 8] = [
    "differs_from_head",
    "not_committed",
    "not_top_of_repository",
    "link_or_folder",
    "too_large",
    "unreadable",
    "invalid",
    "not_pinned",
];

/// The door's home-relative `repo` shape (and the Admin validator's).
pub fn checkout_shaped(rel: &str) -> bool {
    !rel.is_empty()
        && rel.len() <= 200
        && rel
            .split('/')
            .all(|seg| !seg.is_empty() && seg != "." && seg != "..")
        && rel
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "._/-".contains(c))
}

/// The refused repo files the Approvals snapshot lists (the seen list
/// keeps at most 16 checkouts).
pub const REPO_POLICY_REFUSED_MAX: usize = 16;

/// The refusal words whose Admin row names its checkout
/// (`differs_from_head` for the diff button, `not_pinned` for the pin hint).
pub const REPO_POLICY_CHECKOUT_REASONS: &[&str] = &["differs_from_head", "not_pinned"];
