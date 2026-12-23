//! The tools policy file: `tools.toml` in the vulpine config folder, the one
//! file every door reads and none widens. It holds the enabled set (`enabled` opts a tool in, `disabled` switches it
//! off everywhere), `path_discovery`, the allowed origins and a per-door allow list:
//!
//! ```toml
//! schema = "vulpine.tools-policy.v1"
//! path_discovery = "list"                 # "list" (PATH finds listed, never run) or "off" (PATH not scanned)
//! allowed_origins = ["bundled", "pack"]   # the default; a local or adopted tool needs its name in `enabled`
//! enabled = []                            # per-tool opt-in
//! disabled = ["fern_care"]                 # off at every door; wins over `enabled`
//!
//! [doors]                                 # a door named here exposes only these tools; a door not named narrows nothing
//! mcp = ["pi_calendar_today"]
//! ```
//!
//! An absent file is today's behaviour exactly: nothing is refused and PATH is listed. Readers: `vulpine tool run`
//! (the cli door), `vulpine tool list` (`path_discovery`), the pi door (`tool_policy.ts`) and the gateway's tool
//! dispatch (`tool_policy_gate.rs`). Writers: `vulpine tool enable|disable` here and, later, the Admin.
//! The write goes through toml_edit, so an operator's comments and layout survive it, then a sibling file and a
//! rename.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use serde::Deserialize;
use serde_json::{json, Value};

use crate::manifest::is_tool_name;
use crate::tool_index::{DOORS, ORIGINS};

pub const POLICY_SCHEMA: &str = "vulpine.tools-policy.v1";
/// The policy's file name in the vulpine config folder.
pub const POLICY_FILE: &str = "tools.toml";
/// The origins a tool may come from without a per-tool opt-in.
pub const DEFAULT_ORIGINS: [&str; 2] = ["bundled", "pack"];
const MAX_BYTES: u64 = 256 * 1024;

/// What a new file starts as: comments that say what each key does.
const TEMPLATE: &str = r#"# The vulpine tools policy: read by every door (the gateway, pi, `vulpine tool run`, MCP); none
# widens it. `vulpine tool enable|disable <name>` and the Admin write it; comments and layout are kept.
schema = "vulpine.tools-policy.v1"
# "list": vulpine-* programs on PATH are listed and never run. "off": PATH is not scanned.
path_discovery = "list"
# A tool from another origin (local, adopted) runs only when its name is in `enabled`.
allowed_origins = ["bundled", "pack"]
# Opted in (also lets a local or adopted tool through).
enabled = []
# Switched off at every door; wins over `enabled`.
disabled = []
"#;

/// `path_discovery`: no value runs an unregistered program.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PathDiscovery {
    #[default]
    List,
    Off,
}

/// A read policy. [`ToolPolicy::absent`] is the policy of a machine with no file.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ToolPolicy {
    pub path_discovery: PathDiscovery,
    /// `None` without a file: every origin is allowed, as today.
    pub allowed_origins: Option<BTreeSet<String>>,
    pub enabled: BTreeSet<String>,
    pub disabled: BTreeSet<String>,
    pub doors: BTreeMap<String, BTreeSet<String>>,
    /// False for the absent policy.
    pub present: bool,
}

/// Why a door refuses a tool under the policy.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PolicyRefusal {
    Disabled,
    DoorNotAllowed,
    OriginNotAllowed,
}

impl PolicyRefusal {
    pub fn reason(self) -> &'static str {
        match self {
            Self::Disabled => "tool_disabled",
            Self::DoorNotAllowed => "door_not_allowed",
            Self::OriginNotAllowed => "origin_not_allowed",
        }
    }

    /// The hint a door answers; it names no path.
    pub fn hint(self, tool: &str, door: &str) -> String {
        match self {
            Self::Disabled => format!(
                "{tool} is switched off in the tools policy; turn it on with vulpine tool enable {tool} or in the Admin."
            ),
            Self::DoorNotAllowed => {
                format!("the tools policy does not let the {door} door call {tool}.")
            }
            Self::OriginNotAllowed => format!(
                "{tool} comes from an origin the tools policy does not allow; opt it in with vulpine tool enable {tool}."
            ),
        }
    }
}

impl ToolPolicy {
    /// No file: today's behaviour.
    pub fn absent() -> Self {
        Self::default()
    }

    /// Why `door` must refuse `tool`, or `None`. `origin` is the index's record when the door read the index; a door
    /// that does not (the gateway and the pi door today) passes `None` and skips the origin rule.
    pub fn refusal(&self, tool: &str, origin: Option<&str>, door: &str) -> Option<PolicyRefusal> {
        if self.disabled.contains(tool) {
            return Some(PolicyRefusal::Disabled);
        }
        if self
            .doors
            .get(door)
            .is_some_and(|allow| !allow.contains(tool))
        {
            return Some(PolicyRefusal::DoorNotAllowed);
        }
        let allowed = |o: &str| match &self.allowed_origins {
            Some(set) => set.contains(o),
            None => !self.present || DEFAULT_ORIGINS.contains(&o),
        };
        match origin {
            Some(o) if !allowed(o) && !self.enabled.contains(tool) => {
                Some(PolicyRefusal::OriginNotAllowed)
            }
            _ => None,
        }
    }

    pub fn to_json(&self) -> Value {
        let origins: Vec<String> = match &self.allowed_origins {
            Some(set) => set.iter().cloned().collect(),
            None if self.present => DEFAULT_ORIGINS.iter().map(|o| (*o).to_string()).collect(),
            None => ORIGINS.iter().map(|o| (*o).to_string()).collect(),
        };
        json!({
            "schema": POLICY_SCHEMA,
            "present": self.present,
            "path_discovery": match self.path_discovery { PathDiscovery::List => "list", PathDiscovery::Off => "off" },
            "allowed_origins": origins,
            "enabled": self.enabled,
            "disabled": self.disabled,
            "doors": self.doors,
        })
    }
}

/// Why a policy file cannot be used.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PolicyError {
    Unreadable(String),
    Invalid(String),
    WriteFailed(String),
}

impl std::fmt::Display for PolicyError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unreadable(why) => write!(f, "the tools policy cannot be read: {why}"),
            Self::Invalid(why) => write!(f, "the tools policy is not tools-policy.v1: {why}"),
            Self::WriteFailed(why) => write!(f, "the tools policy could not be written: {why}"),
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Raw {
    schema: Option<String>,
    path_discovery: Option<String>,
    allowed_origins: Option<Vec<String>>,
    #[serde(default)]
    enabled: Vec<String>,
    #[serde(default)]
    disabled: Vec<String>,
    #[serde(default)]
    doors: BTreeMap<String, Vec<String>>,
}

fn names(field: &str, list: Vec<String>) -> Result<BTreeSet<String>, PolicyError> {
    list.into_iter()
        .map(|n| {
            if is_tool_name(&n) {
                Ok(n)
            } else {
                Err(PolicyError::Invalid(format!(
                    "{field}: {n:?} is not a tool name"
                )))
            }
        })
        .collect()
}

/// Decode a policy's text. Unknown keys, a wrong schema, an unknown door, origin or `path_discovery` value, and a
/// name that is not a tool name refuse the whole file.
pub fn read_policy_text(text: &str) -> Result<ToolPolicy, PolicyError> {
    let raw: Raw =
        toml::from_str(text).map_err(|e| PolicyError::Invalid(e.message().to_string()))?;
    if let Some(schema) = raw.schema.as_deref().filter(|s| *s != POLICY_SCHEMA) {
        return Err(PolicyError::Invalid(format!(
            "schema is {schema:?}, not {POLICY_SCHEMA}"
        )));
    }
    let path_discovery = match raw.path_discovery.as_deref() {
        None | Some("list") => PathDiscovery::List,
        Some("off") => PathDiscovery::Off,
        Some(other) => {
            return Err(PolicyError::Invalid(format!(
                "path_discovery {other:?} is not \"list\" or \"off\" (no value runs an unregistered program)"
            )))
        }
    };
    let allowed_origins = match raw.allowed_origins {
        None => None,
        Some(list) => Some(
            list.into_iter()
                .map(|o| {
                    if ORIGINS.contains(&o.as_str()) {
                        Ok(o)
                    } else {
                        Err(PolicyError::Invalid(format!(
                            "allowed_origins: {o:?} is not one of {ORIGINS:?}"
                        )))
                    }
                })
                .collect::<Result<BTreeSet<_>, _>>()?,
        ),
    };
    let mut doors = BTreeMap::new();
    for (door, list) in raw.doors {
        if !DOORS.contains(&door.as_str()) {
            return Err(PolicyError::Invalid(format!(
                "doors: {door:?} is not one of {DOORS:?}"
            )));
        }
        let set = names(&format!("doors.{door}"), list)?;
        doors.insert(door, set);
    }
    Ok(ToolPolicy {
        path_discovery,
        allowed_origins,
        enabled: names("enabled", raw.enabled)?,
        disabled: names("disabled", raw.disabled)?,
        doors,
        present: true,
    })
}

/// Read the policy at `path`; a missing file is [`ToolPolicy::absent`]. A link is followed, as the index's is: people
/// keep the file in a dotfiles folder.
pub fn read_policy(path: &Path) -> Result<ToolPolicy, PolicyError> {
    let bytes = match crate::safe_io::read_regular_bounded(path, MAX_BYTES as usize, true) {
        Ok(b) => b,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(ToolPolicy::absent()),
        Err(e) => return Err(PolicyError::Unreadable(e.to_string())),
    };
    let text = String::from_utf8(bytes).map_err(|e| PolicyError::Unreadable(e.to_string()))?;
    read_policy_text(&text)
}

/// `<the vulpine config folder>/tools.toml`, resolved as the index is.
pub fn default_policy_path() -> PathBuf {
    admin_markers::roots::config_dir().join(POLICY_FILE)
}

/// Turn one tool on (`enabled`) or off (`disabled`) in the policy text, keeping everything else as written.
pub fn edit_text(text: &str, tool: &str, on: bool) -> Result<String, PolicyError> {
    if !is_tool_name(tool) {
        return Err(PolicyError::Invalid(format!("{tool:?} is not a tool name")));
    }
    read_policy_text(text)?;
    let mut doc: toml_edit::DocumentMut = text
        .parse()
        .map_err(|e: toml_edit::TomlError| PolicyError::Invalid(e.message().to_string()))?;
    let table = doc.as_table_mut();
    if !table.contains_key("schema") {
        table.insert("schema", toml_edit::value(POLICY_SCHEMA));
    }
    for (key, add) in [("enabled", on), ("disabled", !on)] {
        let item = table
            .entry(key)
            .or_insert_with(|| toml_edit::value(toml_edit::Array::new()));
        let array = item
            .as_array_mut()
            .ok_or_else(|| PolicyError::Invalid(format!("{key} is not a list")))?;
        array.retain(|v| v.as_str() != Some(tool));
        if add {
            array.push(tool);
        }
    }
    let out = doc.to_string();
    read_policy_text(&out)?;
    Ok(out)
}

/// Write `text` atomically: a sibling file (0600), synced, then a rename. A link at `path` is refused, since the rename
/// would put a plain file in its place.
pub fn write_text(path: &Path, text: &str) -> Result<(), PolicyError> {
    static TMP_SEQ: AtomicU64 = AtomicU64::new(0);
    let failed = |e: std::io::Error| PolicyError::WriteFailed(e.to_string());
    crate::safe_io::refuse_link(path)
        .map_err(|e| failed(std::io::Error::new(e.kind(), format!("{e} with --policy"))))?;
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(failed)?;
    }
    let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("tools.toml");
    let staged = path.with_file_name(format!(".{name}.{}.{seq}.partial", std::process::id()));
    let _ = fs::remove_file(&staged);
    let written = crate::safe_io::open_write_nofollow(&staged, false, true, 0o600)
        .and_then(|mut file| {
            file.write_all(text.as_bytes())?;
            file.sync_all()
        })
        .and_then(|()| fs::rename(&staged, path));
    if written.is_err() {
        let _ = fs::remove_file(&staged);
    }
    written.map_err(failed)
}

/// Remove `tools` from `enabled = [...]` in the policy text, keeping `disabled`, comments and layout untouched.
/// Returns the updated text and the names actually removed (in file order, deduplicated).
pub fn remove_enabled_text(
    text: &str,
    tools: &BTreeSet<&str>,
) -> Result<(String, Vec<String>), PolicyError> {
    read_policy_text(text)?;
    if tools.is_empty() {
        return Ok((text.to_string(), Vec::new()));
    }
    let mut doc: toml_edit::DocumentMut = text
        .parse()
        .map_err(|e: toml_edit::TomlError| PolicyError::Invalid(e.message().to_string()))?;
    let Some(item) = doc.as_table_mut().get_mut("enabled") else {
        return Ok((text.to_string(), Vec::new()));
    };
    let array = item
        .as_array_mut()
        .ok_or_else(|| PolicyError::Invalid("enabled is not a list".into()))?;
    let had_leading_space = array
        .get(0)
        .and_then(|v| v.decor().prefix().and_then(|p| p.as_str()))
        .is_some_and(|p| p.starts_with(' ') && !p.contains('\n'));
    let mut removed = Vec::new();
    let mut seen = BTreeSet::new();
    // Walk in reverse so comments attached to a removed item's prefix (including the previous item's
    // inline `# ...` comment in toml_edit) are transferred intact to the next surviving item or trailing.
    for idx in (0..array.len()).rev() {
        let Some(name) = array
            .get(idx)
            .and_then(|v| v.as_str())
            .filter(|n| tools.contains(n))
            .map(str::to_string)
        else {
            continue;
        };
        let carry = array
            .get(idx)
            .and_then(|v| v.decor().prefix().and_then(|p| p.as_str()))
            .and_then(|p| {
                let (before_last_nl, _) = p.rsplit_once('\n')?;
                before_last_nl
                    .contains('#')
                    .then(|| before_last_nl.to_string())
            });
        array.remove(idx);
        if let Some(comment) = carry {
            if let Some(next) = array.get_mut(idx) {
                let next_prefix = next
                    .decor()
                    .prefix()
                    .and_then(|p| p.as_str())
                    .unwrap_or("")
                    .to_string();
                next.decor_mut()
                    .set_prefix(format!("{comment}{next_prefix}"));
            } else {
                let trailing = array.trailing().as_str().unwrap_or("").to_string();
                array.set_trailing(format!("{comment}{trailing}"));
            }
        }
        if seen.insert(name.clone()) {
            removed.push(name);
        }
    }
    removed.reverse();
    if removed.is_empty() {
        return Ok((text.to_string(), removed));
    }
    if !had_leading_space {
        if let Some(first) = array.get_mut(0) {
            if first.decor().prefix().and_then(|p| p.as_str()) == Some(" ") {
                first.decor_mut().set_prefix("");
            }
        }
    }
    let out = doc.to_string();
    read_policy_text(&out)?;
    Ok((out, removed))
}

/// Remove `tools` from `enabled = [...]` in the policy file at `path`.
/// Missing files or files where none of `tools` appear in `enabled` are left untouched on disk.
pub fn remove_enabled(path: &Path, tools: &BTreeSet<&str>) -> Result<Vec<String>, PolicyError> {
    let text = match crate::safe_io::read_regular_bounded(path, MAX_BYTES as usize, true) {
        Ok(bytes) => {
            String::from_utf8(bytes).map_err(|e| PolicyError::Unreadable(e.to_string()))?
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(PolicyError::Unreadable(e.to_string())),
    };
    let (out, removed) = remove_enabled_text(&text, tools)?;
    if !removed.is_empty() {
        write_text(path, &out)?;
    }
    Ok(removed)
}

/// `vulpine tool enable|disable <name>`: edit the file at `path` (a new file starts from the commented template).
pub fn set_enabled(path: &Path, tool: &str, on: bool) -> Result<ToolPolicy, PolicyError> {
    let text = match crate::safe_io::read_regular_bounded(path, MAX_BYTES as usize, true) {
        Ok(bytes) => {
            String::from_utf8(bytes).map_err(|e| PolicyError::Unreadable(e.to_string()))?
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => TEMPLATE.to_string(),
        Err(e) => return Err(PolicyError::Unreadable(e.to_string())),
    };
    let out = edit_text(&text, tool, on)?;
    write_text(path, &out)?;
    read_policy(path)
}

pub const USAGE: &str = "usage: vulpine tool enable|disable <name> [--policy <path>] [--json]

  Turn one tool on or off in the tools policy (tools.toml in the vulpine config folder), which
  every door reads: the gateway, pi, vulpine tool run and MCP. disable switches it off at every
  door; enable opts it in (and lets a local or adopted tool through). Comments are kept.
  Exit codes: 0 written, 1 the file does not read, 2 I/O, 64 usage.";

/// `vulpine tool enable|disable <name> [--policy <path>] [--json]` (`argv` starts after the verb).
pub fn policy_verb(
    verb: &str,
    argv: &[String],
    env: &crate::tool_verbs::Env,
) -> crate::tool_verbs::Outcome {
    use crate::tool_verbs::Outcome;
    let out = |code: u8, stdout: String, stderr: String| Outcome {
        code,
        stdout,
        stderr,
    };
    let usage = |m: &str| out(64, String::new(), format!("{m}\n{USAGE}\n"));
    let on = match verb {
        "enable" => true,
        "disable" => false,
        _ => return usage("vulpine tool: the policy verbs are enable and disable"),
    };
    let (mut names, mut policy, mut as_json) = (Vec::new(), env.policy.clone(), !env.tty);
    let mut it = argv.iter();
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "--json" => as_json = true,
            "--policy" => match it.next() {
                Some(v) => policy = Some(PathBuf::from(v)),
                None => return usage(&format!("vulpine tool {verb}: --policy needs a path")),
            },
            // Everything after it is a name, never a flag.
            "--" => names.extend(it.by_ref().cloned()),
            flag if flag.starts_with('-') => {
                return usage(&format!("vulpine tool {verb}: unknown flag {flag}"))
            }
            word => names.push(word.to_string()),
        }
    }
    let [name] = names.as_slice() else {
        return usage(&format!("vulpine tool {verb} takes one tool name"));
    };
    let path = policy.unwrap_or_else(default_policy_path);
    match set_enabled(&path, name, on) {
        Ok(p) => {
            let value = json!({
                "schema": "vulpine.tool-policy-write.v1",
                "policy": path.display().to_string(),
                "tool": name,
                "enabled": on,
                "state": p.to_json(),
            });
            let text = if as_json {
                format!("{value}\n")
            } else {
                format!("{name} {}d in {}\n", verb, path.display())
            };
            out(0, text, String::new())
        }
        Err(e @ PolicyError::Invalid(_)) => {
            out(1, String::new(), format!("vulpine tool {verb}: {e}\n"))
        }
        Err(e) => out(2, String::new(), format!("vulpine tool {verb}: {e}\n")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_absent_policy_refuses_nothing() {
        let p = ToolPolicy::absent();
        for door in DOORS {
            assert_eq!(p.refusal("fix_cli", Some("adopted"), door), None);
        }
        assert_eq!(p.path_discovery, PathDiscovery::List);
        let tmp = tempfile::tempdir().unwrap();
        assert_eq!(read_policy(&tmp.path().join(POLICY_FILE)).unwrap(), p);
    }

    #[test]
    fn disabled_wins_and_doors_and_origins_narrow() {
        let p = read_policy_text(
            "disabled = [\"fix_cli\"]\nenabled = [\"fix_cli\", \"fix_local\"]\n[doors]\nmcp = [\"fix_ok\"]\n",
        )
        .unwrap();
        assert_eq!(
            p.refusal("fix_cli", None, "gateway"),
            Some(PolicyRefusal::Disabled)
        );
        assert_eq!(p.refusal("fix_ok", None, "mcp"), None);
        assert_eq!(
            p.refusal("fix_other", None, "mcp"),
            Some(PolicyRefusal::DoorNotAllowed)
        );
        assert_eq!(
            p.refusal("fix_other", Some("local"), "cli"),
            Some(PolicyRefusal::OriginNotAllowed)
        );
        assert_eq!(
            p.refusal("fix_local", Some("local"), "cli"),
            None,
            "opted in"
        );
        assert_eq!(p.refusal("fix_other", Some("pack"), "cli"), None);
    }

    #[test]
    fn a_bad_file_is_refused_whole() {
        for bad in [
            "path_discovery = \"run\"\n",
            "allowed_origins = [\"path\"]\n",
            "[doors]\nweb = []\n",
            "disabled = [\"Not A Name\"]\n",
            "schema = \"vulpine.tools-policy.v0\"\n",
            "surprise = 1\n",
        ] {
            assert!(
                matches!(read_policy_text(bad), Err(PolicyError::Invalid(_))),
                "{bad}"
            );
        }
    }

    #[test]
    fn enable_and_disable_keep_comments_and_move_the_name() {
        let text =
            "# mine: keep this\npath_discovery = \"off\" # and this\ndisabled = [\"a_tool\"]\n";
        let on = edit_text(text, "a_tool", true).unwrap();
        assert!(
            on.contains("# mine: keep this") && on.contains("# and this"),
            "{on}"
        );
        let p = read_policy_text(&on).unwrap();
        assert!(p.enabled.contains("a_tool") && !p.disabled.contains("a_tool"));
        assert_eq!(p.path_discovery, PathDiscovery::Off);
        let off = edit_text(&on, "a_tool", false).unwrap();
        let p = read_policy_text(&off).unwrap();
        assert!(p.disabled.contains("a_tool") && !p.enabled.contains("a_tool"));
        assert!(edit_text(text, "Bad", true).is_err());
        assert!(
            edit_text("surprise = 1\n", "a_tool", true).is_err(),
            "never edits a file it cannot read"
        );

        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("cfg").join(POLICY_FILE);
        let p = set_enabled(&path, "a_tool", false).unwrap();
        assert!(p.present && p.disabled.contains("a_tool"));
        let written = fs::read_to_string(&path).unwrap();
        assert!(
            written.starts_with("# The vulpine tools policy"),
            "{written}"
        );
        use std::os::unix::fs::PermissionsExt as _;
        assert_eq!(
            fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o600
        );
    }

    #[test]
    fn remove_enabled_preserves_comments_formatting_and_disabled() {
        let text = "\
# header
schema = \"vulpine.tools-policy.v1\"
enabled = [\"old_a\", \"keep_b\", \"old_c\"] # inline
disabled = [\"old_a\", \"keep_d\"] # untouched
";
        let targets = BTreeSet::from(["old_a", "old_c"]);
        let (out, removed) = remove_enabled_text(text, &targets).unwrap();
        assert_eq!(removed, vec!["old_a", "old_c"]);
        assert!(out.contains("enabled = [\"keep_b\"] # inline"), "{out}");
        assert!(
            out.contains("disabled = [\"old_a\", \"keep_d\"] # untouched"),
            "{out}"
        );
        assert!(out.contains("# header"), "{out}");

        // Missing file is not created.
        let tmp = tempfile::tempdir().unwrap();
        let missing = tmp.path().join("tools.toml");
        assert!(remove_enabled(&missing, &targets).unwrap().is_empty());
        assert!(!missing.exists());
    }
}
