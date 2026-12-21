//! A runtime helper's `--vulpine-manifest` answer: the tool.v1 manifests of the tools it
//! backs, and the stream format the vulpine CLI reads them back with (`vulpine tool adopt`, `vulpine tool check
//! --helper`).
//!
//! The manifests are the catalog's own files, embedded at build time by [`catalog_tool!`], so a helper's answer is
//! the catalog copy byte for byte and there is no second hand-written copy. A pack then needs only the binary.
//!
//! The stream (`vulpine.helper-manifest.v1`) is one segment per file, each a header line and the file's exact bytes:
//!
//! ```text
//! #:vulpine-manifest <tool> <file> <length in bytes>\n
//! <the file's bytes>\n
//! ```
//!
//! `<file>` is `tool.toml`, or the guide the manifest names (a plain file name). A tool's `tool.toml` segment comes
//! first. The header is a TOML comment, so a stream of one manifest and no guide is still a TOML document. A
//! third-party program may print a bare TOML manifest instead (no header); [`parse`] answers that as [`Answer::Plain`].

use std::collections::{HashMap, HashSet};
use std::fmt::Write as _;

pub mod renamed;
pub use renamed::Renamed;

/// The flag a helper answers.
pub const FLAG: &str = "--vulpine-manifest";
/// The stream's name, for the docs and the CLI's report.
pub const STREAM: &str = "vulpine.helper-manifest.v1";
/// Every segment's header starts with this.
pub const HEADER: &str = "#:vulpine-manifest ";
/// The manifest's file name in a segment.
pub const MANIFEST_FILE: &str = "tool.toml";
/// Maximum total bytes accepted by [`parse`] (16 MiB).
pub const MAX_STREAM_BYTES: usize = 16 * 1024 * 1024;
/// Maximum segments accepted in one stream by [`parse`].
pub const MAX_SEGMENTS: usize = 1024;
/// Maximum byte length of a local tool or file name (POSIX NAME_MAX).
pub const MAX_LOCAL_NAME_BYTES: usize = 255;

/// One tool a helper backs: its catalog manifest and, when the manifest names one, its guide.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Embedded {
    pub tool: &'static str,
    pub manifest: &'static str,
    /// The guide's file name and bytes.
    pub guide: Option<(&'static str, &'static str)>,
}

/// Embed a catalog tool (the brain's catalog) at build time, from a crate under `crates/` of a source tree
/// that holds that catalog (this repository does not: the macro compiles here, but cannot be expanded):
/// `catalog_tool!("pi_presence", "guide.md")`, or `catalog_tool!("pi_x")` for a manifest that names no guide.
#[macro_export]
macro_rules! catalog_tool {
    ($tool:literal) => {
        $crate::Embedded {
            tool: $tool,
            manifest: include_str!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../catalog/pi/tools/",
                $tool,
                "/tool.toml"
            )),
            guide: None,
        }
    };
    ($tool:literal, $guide:literal) => {
        $crate::Embedded {
            tool: $tool,
            manifest: include_str!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../catalog/pi/tools/",
                $tool,
                "/tool.toml"
            )),
            guide: Some((
                $guide,
                include_str!(concat!(
                    env!("CARGO_MANIFEST_DIR"),
                    "/../../catalog/pi/tools/",
                    $tool,
                    "/",
                    $guide
                )),
            )),
        }
    };
}

/// True when a helper was asked for its manifests: its arguments (without the program name) are exactly the flag.
pub fn requested<S: AsRef<str>>(args: &[S]) -> bool {
    matches!(args, [only] if only.as_ref() == FLAG)
}

/// The stream for `tools`, in their order.
pub fn render(tools: &[Embedded]) -> String {
    let mut out = String::new();
    for t in tools {
        segment(&mut out, t.tool, MANIFEST_FILE, t.manifest);
        if let Some((file, text)) = t.guide {
            segment(&mut out, t.tool, file, text);
        }
    }
    out
}

fn segment(out: &mut String, tool: &str, file: &str, text: &str) {
    // REASON: writing to a String cannot fail.
    let _written = writeln!(out, "{HEADER}{tool} {file} {}", text.len());
    out.push_str(text);
    out.push('\n');
}

/// What a helper's main does first: print the stream and exit 0 when asked, else return.
pub fn answer<S: AsRef<str>>(args: &[S], tools: &[Embedded]) {
    if requested(args) {
        use std::io::Write as _;
        let mut stdout = std::io::stdout();
        // REASON: a closed pipe leaves nothing to report to; the exit code is the answer.
        let _written = stdout.write_all(render(tools).as_bytes());
        let _flushed = stdout.flush();
        std::process::exit(0);
    }
}

/// One file read back from a stream.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Segment {
    pub tool: String,
    pub file: String,
    pub text: String,
}

/// A program's `--vulpine-manifest` answer, read back.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Answer {
    /// The segmented stream.
    Stream(Vec<Segment>),
    /// A bare TOML manifest (no header): a third-party program's one manifest, with no guide.
    Plain(String),
}

fn is_invisible_or_bidi(c: char) -> bool {
    matches!(
        c,
        '\u{00AD}'
            | '\u{061C}'
            | '\u{200B}'
            | '\u{200E}'
            | '\u{200F}'
            | '\u{2028}'..='\u{202E}'
            | '\u{2060}'
            | '\u{2066}'..='\u{2069}'
            | '\u{FEFF}'
            | '\u{E0000}'..='\u{E007F}'
    )
}

/// A file name a segment may carry: `tool.toml`, or a plain local file name (no folder, not hidden).
pub fn is_local_file(file: &str) -> bool {
    !file.is_empty()
        && file.len() <= MAX_LOCAL_NAME_BYTES
        && !file.starts_with('.')
        && !file.contains(['/', '\\', '\0', ':'])
        && file
            .chars()
            .all(|c| !c.is_whitespace() && !c.is_control() && !is_invisible_or_bidi(c))
}

/// Read a program's answer back. A stream must hold well-formed segments, each tool's `tool.toml` before its other
/// files, and no file twice.
pub fn parse(stdout: &str) -> Result<Answer, String> {
    if stdout.len() > MAX_STREAM_BYTES {
        return Err(format!(
            "manifest stream is {} bytes, over {MAX_STREAM_BYTES}",
            stdout.len()
        ));
    }
    if !stdout.starts_with(HEADER) {
        return Ok(Answer::Plain(stdout.to_string()));
    }
    let mut rest = stdout;
    let mut out: Vec<Segment> = Vec::new();
    let mut seen_pairs: HashSet<(String, String)> = HashSet::new();
    let mut tool_casing: HashMap<String, String> = HashMap::new();
    let mut manifest_tools: HashSet<String> = HashSet::new();
    while !rest.is_empty() {
        if out.len() >= MAX_SEGMENTS {
            return Err(format!("stream exceeds {MAX_SEGMENTS} segments"));
        }
        let (line, after) = rest
            .split_once('\n')
            .ok_or("a segment header has no line end")?;
        let fields = line
            .strip_prefix(HEADER)
            .ok_or_else(|| format!("expected a segment header, found {line:?}"))?;
        let parts: Vec<&str> = fields.split(' ').collect();
        let [tool, file, len] = parts.as_slice() else {
            return Err(format!(
                "a segment header is not <tool> <file> <length>: {line:?}"
            ));
        };
        if len.is_empty() || !len.bytes().all(|b| b.is_ascii_digit()) {
            return Err(format!("a segment length is not a number: {line:?}"));
        }
        let len: usize = len
            .parse()
            .map_err(|error| format!("a segment length is not a number: {line:?} ({error})"))?;
        if !is_local_file(tool) || !is_local_file(file) {
            return Err(format!(
                "a segment names no tool or a file outside its folder: {line:?}"
            ));
        }
        let text = after
            .get(..len)
            .ok_or_else(|| format!("{tool} {file}: the stream ends before {len} bytes"))?;
        rest = after[len..]
            .strip_prefix('\n')
            .ok_or_else(|| format!("{tool} {file}: no line end after its {len} bytes"))?;
        let tool_fold = tool.to_ascii_lowercase();
        let file_fold = file.to_ascii_lowercase();
        if let Some(prev) = tool_casing.get(&tool_fold) {
            if prev != *tool {
                return Err(format!(
                    "tool {tool:?} collides case-insensitively with {prev:?}"
                ));
            }
        } else {
            tool_casing.insert(tool_fold.clone(), (*tool).to_string());
        }
        if !seen_pairs.insert((tool_fold, file_fold)) {
            return Err(format!("{tool} {file} is in the stream twice"));
        }
        if *file == MANIFEST_FILE {
            manifest_tools.insert((*tool).to_string());
        } else if !manifest_tools.contains(*tool) {
            return Err(format!(
                "{tool} {file} comes before {tool}'s {MANIFEST_FILE}"
            ));
        }
        out.push(Segment {
            tool: (*tool).to_string(),
            file: (*file).to_string(),
            text: text.to_string(),
        });
    }
    Ok(Answer::Stream(out))
}

/// The guide a manifest's text names (`guide = "<file>"` at the top level), read without a TOML parser.
pub fn guide_named(manifest: &str) -> Option<String> {
    let mut found: Option<String> = None;
    for line in manifest.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            break;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        if key.trim() == "guide" {
            let value = value.trim_start();
            let rest = value.strip_prefix('"')?;
            let (inside, after) = rest.split_once('"')?;
            let trailing = after.trim_start();
            if inside.is_empty() || (!trailing.is_empty() && !trailing.starts_with('#')) {
                return None;
            }
            if found.replace(inside.to_string()).is_some() {
                return None;
            }
        }
    }
    found
}

/// A helper's own test: no tool twice, and each embedded guide is the one its manifest names (and none when it names
/// none). The bytes need no check: `catalog_tool!` embeds the catalog's files.
pub fn self_check(tools: &[Embedded]) -> Result<(), String> {
    for (i, t) in tools.iter().enumerate() {
        if !is_local_file(t.tool) {
            return Err(format!("tool name {:?} is not a local name", t.tool));
        }
        if tools[..i]
            .iter()
            .any(|o| o.tool.eq_ignore_ascii_case(t.tool))
        {
            return Err(format!("{} is embedded twice", t.tool));
        }
        if let Some((file, _)) = t.guide {
            if !is_local_file(file) {
                return Err(format!("{}: guide {:?} is not a local file", t.tool, file));
            }
        }
        let named = guide_named(t.manifest);
        if let Some(ref file) = named {
            if !is_local_file(file) {
                return Err(format!("{}: guide {:?} is not a local file", t.tool, file));
            }
        }
        let embedded = t.guide.map(|(file, _)| file.to_string());
        if named != embedded {
            return Err(format!(
                "{}: the manifest names guide {named:?}, the helper embeds {embedded:?}",
                t.tool
            ));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const ONE: Embedded = Embedded {
        tool: "fix_one",
        manifest: "schema = \"vulpine.tool.v1\"\nname = \"fix_one\"\nguide = \"guide.md\"\n",
        guide: Some((
            "guide.md",
            "Say it.\n#:vulpine-manifest fix_two tool.toml 3\n",
        )),
    };
    const TWO: Embedded = Embedded {
        tool: "fix_two",
        manifest: "name = \"fix_two\"",
        guide: None,
    };

    #[test]
    fn a_rendered_stream_reads_back_byte_for_byte() {
        let stream = render(&[ONE, TWO]);
        assert!(stream.starts_with(&format!(
            "#:vulpine-manifest fix_one tool.toml {}\n",
            ONE.manifest.len()
        )));
        let Ok(Answer::Stream(segments)) = parse(&stream) else {
            panic!("{stream}");
        };
        let got: Vec<(&str, &str, &str)> = segments
            .iter()
            .map(|s| (s.tool.as_str(), s.file.as_str(), s.text.as_str()))
            .collect();
        assert_eq!(
            got,
            [
                ("fix_one", "tool.toml", ONE.manifest),
                ("fix_one", "guide.md", ONE.guide.unwrap().1),
                ("fix_two", "tool.toml", TWO.manifest),
            ]
        );
    }

    #[test]
    fn a_bare_manifest_is_plain_and_a_broken_stream_is_refused() {
        assert_eq!(
            parse("name = \"x\"\n"),
            Ok(Answer::Plain("name = \"x\"\n".into()))
        );
        for broken in [
            "#:vulpine-manifest a tool.toml 99\nshort\n",
            "#:vulpine-manifest a tool.toml 1\nxy",
            "#:vulpine-manifest a guide.md 1\nx\n",
            "#:vulpine-manifest a ../x 1\nx\n",
            "#:vulpine-manifest a tool.toml 1\nx\n#:vulpine-manifest a tool.toml 1\nx\n",
            "#:vulpine-manifest a tool.toml\nx\n",
        ] {
            assert!(parse(broken).is_err(), "{broken:?}");
        }
    }

    #[test]
    fn the_flag_alone_asks_and_the_guide_must_match_the_manifest() {
        assert!(requested(&["--vulpine-manifest"]));
        assert!(!requested(&["--vulpine-manifest", "x"]));
        assert!(!requested::<&str>(&[]));
        assert_eq!(self_check(&[ONE, TWO]), Ok(()));
        let wrong = Embedded { guide: None, ..ONE };
        assert!(self_check(&[wrong]).is_err());
        assert!(self_check(&[TWO, TWO]).is_err());
        assert_eq!(
            guide_named("guide_pinned = true\nguide = \"g.md\" # x\n"),
            Some("g.md".into())
        );
        assert_eq!(guide_named("[handler]\nguide = \"g.md\"\n"), None);
    }
}
