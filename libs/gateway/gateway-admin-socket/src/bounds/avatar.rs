//! The avatar row's bounds, with the frame's verb list and name bound: declared verbs, vocabulary names, the last action, the motion
//! plan, the receipts and the rig report.

use vulpine_protocol::{
    AdminAvatarMotionPlan, AdminAvatarOutcome, AdminAvatarReceipts, AdminAvatarRig,
    AdminAvatarRouting, AvatarReceiptOutcome, AvatarRigMood,
};

/// At most this many names per verb in a published vocabulary; a longer
/// list keeps its first names (a name is 1..=64 chars; others are ignored).
pub const MAX_AVATAR_VOCABULARY: usize = 128;

/// At most this many declared verbs on the Admin row.
pub const MAX_ADMIN_DECLARED_VERBS: usize = 16;

pub const AVATAR_SOURCE_WORDS: [&str; 4] = [
    "llm_directive",
    "requested_emotion",
    "contextual_fallback",
    "text_fallback",
];

/// A name the Admin prints: not blank, at most [`AVATAR_NAME_MAX_CHARS`], no control or hidden direction character.
pub fn admin_name(name: &str) -> bool {
    !name.trim().is_empty()
        && name.chars().count() <= AVATAR_NAME_MAX_CHARS
        && !name.chars().any(crate::sensitive::is_unsafe_admin_char)
}

/// The Admin validator's rule for a row's avatar fields.
pub fn admin_avatar_row_is_valid(
    declared: &[String],
    routing: Option<&AdminAvatarRouting>,
) -> bool {
    let names_ok =
        |names: &[String], cap: usize| names.len() <= cap && names.iter().all(|n| admin_name(n));
    if !names_ok(declared, MAX_ADMIN_DECLARED_VERBS) {
        return false;
    }
    let Some(routing) = routing else {
        return true;
    };
    let vocabulary_ok = routing.vocabulary.as_ref().is_none_or(|vocabulary| {
        [&vocabulary.set_expression, &vocabulary.play_animation]
            .into_iter()
            .flatten()
            .all(|names| names_ok(names, MAX_AVATAR_VOCABULARY))
    });
    let last_ok = routing.last.as_ref().is_none_or(|last| {
        (AVATAR_VERBS.contains(&last.verb.as_str()) || last.verb == "unknown")
            && last.argument.as_deref().is_none_or(admin_name)
            && last.at_ms > 0
            && (last.outcome == AdminAvatarOutcome::Refused) == last.reason.is_some()
            && last
                .source
                .as_deref()
                .is_none_or(|source| AVATAR_SOURCE_WORDS.contains(&source))
    });
    let counted = routing.last.is_none() || routing.routed.saturating_add(routing.refused) > 0;
    let plan_ok = routing
        .motion_plan
        .as_ref()
        .is_none_or(admin_motion_plan_is_valid);
    let receipts_ok = routing
        .receipts
        .as_ref()
        .is_none_or(admin_avatar_receipts_are_valid);
    vocabulary_ok && last_ok && counted && plan_ok && receipts_ok
}

/// A closed trace word (1..=32 of `a-z` and `_`).
pub fn closed_word(word: &str) -> bool {
    (1..=32).contains(&word.len()) && word.bytes().all(|b| b.is_ascii_lowercase() || b == b'_')
}

/// The Admin validator's rule for a row's last motion
/// plan: closed words, a margin in 0..=1, a verb of the five, a time.
pub fn admin_motion_plan_is_valid(plan: &AdminAvatarMotionPlan) -> bool {
    closed_word(&plan.decision)
        && plan
            .margin
            .is_none_or(|margin| margin.is_finite() && (0.0..=1.0).contains(&margin))
        && plan
            .verb
            .as_deref()
            .is_none_or(|verb| AVATAR_VERBS.contains(&verb))
        && plan.at_ms > 0
}

/// The Admin validator's rule for a row's avatar receipts: a reason
/// only on a refusal, a latest receipt only once one was counted.
pub fn admin_avatar_receipts_are_valid(receipts: &AdminAvatarReceipts) -> bool {
    let verb_ok = receipts
        .last_verb
        .as_deref()
        .is_none_or(|verb| AVATAR_VERBS.contains(&verb) || verb == "unknown");
    let reason_ok = match receipts.last_outcome {
        Some(AvatarReceiptOutcome::Refused) => receipts.last_reason.is_some(),
        Some(AvatarReceiptOutcome::Drawn) | None => receipts.last_reason.is_none(),
    };
    let counted =
        receipts.last_outcome.is_none() || receipts.drawn.saturating_add(receipts.refused) > 0;
    verb_ok && reason_ok && counted
}

/// The longest decode time a rig report may carry (ms).
pub const MAX_RIG_DECODE_MS: u32 = 600_000;

pub fn rig_word(word: &Option<String>) -> bool {
    word.as_deref().is_none_or(admin_name)
}

/// The most decoded memory a rig report may claim (4 GiB).
pub const MAX_RIG_HELD_BYTES: u64 = 1 << 32;

/// The Admin validator's rule for a row's `avatar_rig`.
pub fn admin_avatar_rig_is_valid(rig: &AdminAvatarRig) -> bool {
    rig_word(&rig.manifest_id)
        && rig_word(&rig.state)
        && rig.decode_ms.is_none_or(|ms| ms <= MAX_RIG_DECODE_MS)
        && rig.at_ms > 0
        && rig
            .held_bytes
            .is_none_or(|bytes| bytes <= MAX_RIG_HELD_BYTES)
        && rig.scale_pct.is_none_or(|pct| (1..=100).contains(&pct))
        && rig_word(&rig.drawn_as)
        && rig_mood_is_valid(rig.mood.as_ref())
}

/// A rig report's mood layer is two Admin names (the mood
/// and the emotion it folds to), or absent.
pub fn rig_mood_is_valid(mood: Option<&AvatarRigMood>) -> bool {
    mood.is_none_or(|mood| admin_name(&mood.name) && admin_name(&mood.folds_to))
}

/// The five verbs, in the contract's order.
pub const AVATAR_VERBS: [&str; 5] = [
    "set_expression",
    "play_animation",
    "set_state",
    "focus",
    "clear",
];

pub const AVATAR_NAME_MAX_CHARS: usize = 64;
