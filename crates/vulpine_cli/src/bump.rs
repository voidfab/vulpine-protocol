//! `--against <old tool.toml>`: the semver bump a change needs (contract "Versions"), and whether the
//! declared `version` bump covers it.
//!
//! - major: an action, op, view or argument removed (a rename is a removal), a type changed, a bound tightened, an
//!   argument made required or a required one added, or an approval made stricter;
//! - minor: an action, op, view or optional argument added, an enum value added, a bound loosened;
//! - patch: anything else that differs.

use std::fmt;

use crate::manifest::{parse_semver, ArgSpec, ArgType, ManifestAction, ToolManifest};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Bump {
    None,
    Patch,
    Minor,
    Major,
}

impl fmt::Display for Bump {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::None => "none",
            Self::Patch => "patch",
            Self::Minor => "minor",
            Self::Major => "major",
        })
    }
}

/// What `--against` found.
#[derive(Clone, Debug, PartialEq)]
pub struct BumpReport {
    pub old_version: String,
    pub new_version: String,
    pub required: Bump,
    /// The declared bump; none when the version went down.
    pub declared: Option<Bump>,
    /// One line per change that set the requirement (`major: action get removed`).
    pub reasons: Vec<String>,
    pub pass: bool,
}

struct Diff {
    required: Bump,
    reasons: Vec<String>,
}

impl Diff {
    fn note(&mut self, bump: Bump, reason: String) {
        self.required = self.required.max(bump);
        self.reasons.push(format!("{bump}: {reason}"));
    }
}

fn widen(diff: &mut Diff, at: &str, what: &str, tighter: bool, looser: bool) {
    if tighter {
        diff.note(Bump::Major, format!("{at}: {what} tightened"));
    } else if looser {
        diff.note(Bump::Minor, format!("{at}: {what} loosened"));
    }
}

fn compare_type(diff: &mut Diff, at: &str, old: &ArgType, new: &ArgType) {
    match (old, new) {
        (ArgType::String { max: om, min: on }, ArgType::String { max: nm, min: nn }) => {
            widen(diff, at, "max", nm < om, nm > om);
            let (on, nn) = (on.unwrap_or(0.0), nn.unwrap_or(0.0));
            widen(diff, at, "min", nn > on, nn < on);
        }
        (ArgType::Integer { min: on, max: om }, ArgType::Integer { min: nn, max: nm })
        | (ArgType::Number { min: on, max: om }, ArgType::Number { min: nn, max: nm }) => {
            widen(diff, at, "range", nn > on || nm < om, nn < on || nm > om);
        }
        (ArgType::Enum { values: ov }, ArgType::Enum { values: nv }) => {
            for gone in ov.iter().filter(|v| !nv.contains(v)) {
                diff.note(Bump::Major, format!("{at}: value {gone} removed"));
            }
            for added in nv.iter().filter(|v| !ov.contains(v)) {
                diff.note(Bump::Minor, format!("{at}: value {added} added"));
            }
        }
        (
            ArgType::List {
                of: oo,
                max_items: om,
            },
            ArgType::List {
                of: no,
                max_items: nm,
            },
        ) => {
            widen(diff, at, "max_items", nm < om, nm > om);
            compare_arg(diff, &format!("{at}.of"), oo, no);
        }
        (ArgType::Object { fields: of }, ArgType::Object { fields: nf }) => {
            compare_args(diff, at, of, nf, &[])
        }
        (ArgType::Boolean, ArgType::Boolean) => {}
        _ => diff.note(
            Bump::Major,
            format!("{at}: type {} became {}", old.name(), new.name()),
        ),
    }
}

fn compare_arg(diff: &mut Diff, at: &str, old: &ArgSpec, new: &ArgSpec) {
    if !old.required && new.required {
        diff.note(Bump::Major, format!("{at}: made required"));
    } else if old.required && !new.required {
        diff.note(Bump::Minor, format!("{at}: made optional"));
    }
    compare_type(diff, at, &old.ty, &new.ty);
}

fn compare_args(
    diff: &mut Diff,
    at: &str,
    old: &[(String, ArgSpec)],
    new: &[(String, ArgSpec)],
    skip: &[&str],
) {
    for (name, spec) in old.iter().filter(|(n, _)| !skip.contains(&n.as_str())) {
        match new.iter().find(|(n, _)| n == name) {
            Some((_, now)) => compare_arg(diff, &format!("{at}.{name}"), spec, now),
            None => diff.note(Bump::Major, format!("{at}.{name}: removed")),
        }
    }
    for (name, spec) in new.iter().filter(|(n, _)| !skip.contains(&n.as_str())) {
        if !old.iter().any(|(n, _)| n == name) {
            let (bump, word) = if spec.required {
                (Bump::Major, "required")
            } else {
                (Bump::Minor, "optional")
            };
            diff.note(bump, format!("{at}.{name}: {word} argument added"));
        }
    }
}

fn compare_words(
    diff: &mut Diff,
    at: &str,
    kind: &str,
    old: Option<&Vec<String>>,
    new: Option<&Vec<String>>,
) {
    let (old, new) = (
        old.map_or(&[][..], |v| v.as_slice()),
        new.map_or(&[][..], |v| v.as_slice()),
    );
    for gone in old.iter().filter(|w| !new.contains(w)) {
        diff.note(Bump::Major, format!("{at}: {kind} {gone} removed"));
    }
    for added in new.iter().filter(|w| !old.contains(w)) {
        diff.note(Bump::Minor, format!("{at}: {kind} {added} added"));
    }
}

fn compare_action(diff: &mut Diff, name: &str, old: &ManifestAction, new: &ManifestAction) {
    let at = format!("actions.{name}");
    if new.approval > old.approval {
        diff.note(
            Bump::Major,
            format!(
                "{at}: approval {} became {}",
                old.approval.as_str(),
                new.approval.as_str()
            ),
        );
    }
    compare_words(diff, &at, "op", old.ops.as_ref(), new.ops.as_ref());
    compare_words(diff, &at, "view", old.views.as_ref(), new.views.as_ref());
    // `op` and `what` are the ops and views as enums; compared above, so skipped here when either side derives them.
    let mut skip = Vec::new();
    if old.ops.is_some() || new.ops.is_some() {
        skip.push("op");
    }
    if old.views.is_some() || new.views.is_some() {
        skip.push("what");
    }
    compare_args(diff, &format!("{at}.args"), &old.args, &new.args, &skip);
}

fn declared(old: &str, new: &str) -> Option<Bump> {
    let (o, n) = (parse_semver(old)?, parse_semver(new)?);
    if n < o {
        return None;
    }
    Some(if n.0 > o.0 {
        Bump::Major
    } else if n.1 > o.1 {
        Bump::Minor
    } else if n.2 > o.2 {
        Bump::Patch
    } else {
        Bump::None
    })
}

/// Compare two compiled manifests of one tool.
pub fn against(old: &ToolManifest, new: &ToolManifest) -> BumpReport {
    let mut diff = Diff {
        required: Bump::None,
        reasons: Vec::new(),
    };
    for (name, action) in &old.actions {
        match new.action(name) {
            Some(now) => compare_action(&mut diff, name, action, now),
            None => diff.note(Bump::Major, format!("action {name} removed")),
        }
    }
    for (name, _) in new.actions.iter().filter(|(n, _)| old.action(n).is_none()) {
        diff.note(Bump::Minor, format!("action {name} added"));
    }
    let mut old_same_version = old.clone();
    old_same_version.version.clone_from(&new.version);
    if diff.required == Bump::None && old_same_version != *new {
        diff.note(Bump::Patch, "the manifest or its guide changed".into());
    }
    let declared = declared(&old.version, &new.version);
    let pass = declared.is_some_and(|d| d >= diff.required);
    BumpReport {
        old_version: old.version.clone(),
        new_version: new.version.clone(),
        required: diff.required,
        declared,
        reasons: diff.reasons,
        pass,
    }
}
