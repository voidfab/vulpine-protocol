//! See docs/contracts/file.v1.md: the body of `file.v1`, a file the gateway shows from its own
//! disk, its bounds, the words a frontend and a card say about it, and its card projection.
//!
//! The render carries no bytes: a mutation line is bounded at 8 KiB. It names the file (its name, sniffed type, size
//! and SHA-256); a frontend that declared `file.v1` fetches the bytes by that hash over its own connection
//! (`ClientControl::FileFetch`, answered with `ServerEvent::FileChunk` frames), and keeps them by hash.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::{
    render_limits as lim, render_text_ok, spoken_hex_token, CardSpec, ListBlock, ListRow,
    PanelBlock, RenderRefusal, TextBlock,
};

/// The render kind id of a shown file.
pub const FILE_KIND: &str = "file.v1";
/// The most bytes a shown file may have, whatever a gateway's `[files] max_bytes` says (its default is 32 MiB).
pub const FILE_MAX_BYTES_CEILING: u64 = 256 * 1024 * 1024;
/// The bytes one `file_chunk` frame carries before base64 (a 512 KiB piece is about 700 KB on the wire, far under
/// the WebSocket's 16 MiB frame).
pub const FILE_CHUNK_BYTES: usize = 512 * 1024;
/// A file name's characters.
pub const FILE_NAME_MAX: usize = 255;
/// A media type's characters (`application/vnd.openxmlformats-officedocument.wordprocessingml.document` is 71).
pub const FILE_MIME_MAX: usize = 100;
/// The most pages a `page` may name.
pub const FILE_PAGE_MAX: u32 = 100_000;
/// The most files a find's chooser offers (`FileSpec::choices`).
pub const FILE_CHOICES_MAX: usize = 3;
/// A choice's folder in words (`Documents/Taxes`), characters.
pub const FILE_FOLDER_MAX: usize = 120;

/// The body of `file.v1`. `title` and `summary` are card.v1's (the summary is the one line a reply may
/// say aloud, and what a frontend that cannot show files draws); `name` is the file's name (never its folder);
/// `mime` the type the gateway sniffed from its bytes; `size` its bytes; `sha256` the lowercase hex digest a
/// frontend fetches it by; `page` the PDF page to open first (1-based).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct FileSpec {
    pub title: String,
    pub summary: String,
    pub name: String,
    pub mime: String,
    #[ts(type = "number")]
    pub size: u64,
    pub sha256: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub page: Option<u32>,
    /// A find the gateway could not settle (`pi_show_file {describe}`): up to
    /// three files that match the operator's words, for the operator to choose among on the screen. A window that
    /// draws files shows a chooser and draws none of them until one is tapped; the tap fetches that choice by its
    /// hash (`file_fetch`, granted with the render). The outer fields name the first choice, so a window that
    /// predates the field shows the best match. Never sent to the brain: it hears only that it asked.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub choices: Vec<FileChoice>,
}

/// One file a find's chooser offers: its name, the folder it is in (from its allowed folder down,
/// `Documents/Taxes`), its sniffed type, its size and the SHA-256 a window fetches it by once it is chosen.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct FileChoice {
    pub name: String,
    pub folder: String,
    pub mime: String,
    #[ts(type = "number")]
    pub size: u64,
    pub sha256: String,
}

/// Whether `text` is a SHA-256 as `file.v1` names one: 64 lowercase hex digits.
pub fn is_sha256_hex(text: &str) -> bool {
    text.len() == 64 && text.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// Whether `mime` is a `type/subtype` in lowercase (letters, digits, `.`, `+`, `-`).
fn mime_ok(mime: &str) -> bool {
    let Some((kind, sub)) = mime.split_once('/') else {
        return false;
    };
    let part = |p: &str| {
        !p.is_empty()
            && p.bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"+.-".contains(&b))
    };
    mime.len() <= FILE_MIME_MAX && part(kind) && part(sub)
}

/// The kind of file a media type names, in words a card and a voice may say ("a PDF", "an image").
pub fn file_kind_words(mime: &str) -> &'static str {
    match mime {
        "application/pdf" => "PDF",
        "image/svg+xml" => "SVG drawing",
        "image/gif" => "GIF",
        "text/markdown" => "Markdown document",
        "text/plain" => "text file",
        "text/csv" => "CSV table",
        "application/json" => "JSON file",
        "model/gltf-binary" | "model/gltf+json" => "3D model",
        m if m.starts_with("image/") => "image",
        m if m.starts_with("video/") => "video",
        m if m.starts_with("audio/") => "sound file",
        m if m.starts_with("text/") => "source file",
        _ => "file",
    }
}

/// A size in the words a card shows: `512 bytes`, `14 KB`, `2.1 MB` (powers of 1024, one decimal under ten).
pub fn file_size_words(size: u64) -> String {
    const KB: f64 = 1024.0;
    let s = size as f64;
    let (value, unit) = if s < KB {
        return format!("{size} bytes");
    } else if s < KB * KB {
        (s / KB, "KB")
    } else if s < KB * KB * KB {
        (s / KB / KB, "MB")
    } else {
        (s / KB / KB / KB, "GB")
    };
    if value < 10.0 {
        format!("{value:.1} {unit}")
    } else {
        format!("{value:.0} {unit}")
    }
}

/// A shown file as the card a frontend that draws cards but no files shows: its title, its summary as
/// the one text block, and a note that says where it shows in full.: a chooser's card lists its
/// choices (each by a card-safe name and its kind and size) and says where to choose.
pub fn file_card(file: &FileSpec) -> CardSpec {
    let (block, note) = if file.choices.is_empty() {
        (
            PanelBlock::Text(TextBlock {
                text: file.summary.clone(),
            }),
            FILE_CARD_NOTE,
        )
    } else {
        let rows = file
            .choices
            .iter()
            .map(|choice| ListRow {
                label: choice_label(choice),
                detail: Some(file_summary(&choice.mime, choice.size, None)),
                value: None,
                unit: None,
                delta: None,
                state: None,
                share: None,
            })
            .collect();
        (
            PanelBlock::List(ListBlock { rows, more: None }),
            FILE_CHOICES_NOTE,
        )
    };
    CardSpec {
        title: file.title.clone(),
        subtitle: None,
        summary: file.summary.clone(),
        flag: None,
        headline: None,
        blocks: vec![block],
        note: Some(note.to_string()),
    }
}

/// A choice as a card's list row names it: its name when that is plain words of at most a row's 60
/// characters (no hex token), else its kind in words.
pub fn choice_label(choice: &FileChoice) -> String {
    let title = file_title(None, &choice.name, &choice.mime);
    if title.chars().count() <= 60 {
        return title;
    }
    file_title(None, "", &choice.mime)
}

/// The note on a file's card projection.
pub const FILE_CARD_NOTE: &str = "A file; it shows in full in the conversation window.";
/// The note on a chooser's card projection.
pub const FILE_CHOICES_NOTE: &str = "Choose one in the conversation window.";

/// `file.v1`'s bounds: its title and summary as a card's (no hex, no markup), a plain name with no
/// folder, a lowercase media type, a size within the ceiling, a 64-digit lowercase SHA-256 and a page from 1.
pub(crate) fn validate_file(file: &FileSpec) -> Result<(), RenderRefusal> {
    crate::validate_card_at(&file_card(file)).map_err(|(refusal, _)| refusal)?;
    if !render_text_ok(&file.name, FILE_NAME_MAX, true)
        || file.name.contains(['/', '\\'])
        || file.name == "."
        || file.name == ".."
    {
        return Err(RenderRefusal::BadText);
    }
    if !mime_ok(&file.mime) || !is_sha256_hex(&file.sha256) {
        return Err(RenderRefusal::BadEnvelope);
    }
    if file.size > FILE_MAX_BYTES_CEILING {
        return Err(RenderRefusal::OverLimit);
    }
    if file
        .page
        .is_some_and(|page| page == 0 || page > FILE_PAGE_MAX)
    {
        return Err(RenderRefusal::BadEnvelope);
    }
    if file.choices.len() > FILE_CHOICES_MAX {
        return Err(RenderRefusal::OverLimit);
    }
    file.choices.iter().try_for_each(validate_choice)
}

/// A chooser's choice, bounded as a shown file's name, type, size and hash, with a plain folder.
fn validate_choice(choice: &FileChoice) -> Result<(), RenderRefusal> {
    if !render_text_ok(&choice.name, FILE_NAME_MAX, true)
        || choice.name.contains(['/', '\\'])
        || choice.name == "."
        || choice.name == ".."
        || !render_text_ok(&choice.folder, FILE_FOLDER_MAX, false)
        || choice.folder.contains('\\')
        || choice.folder.starts_with('/')
        || choice.folder.ends_with('/')
        || choice.folder.split('/').any(|part| {
            !choice.folder.is_empty() && (part.is_empty() || part == "." || part == "..")
        })
    {
        return Err(RenderRefusal::BadText);
    }
    if !mime_ok(&choice.mime) || !is_sha256_hex(&choice.sha256) {
        return Err(RenderRefusal::BadEnvelope);
    }
    if choice.size > FILE_MAX_BYTES_CEILING {
        return Err(RenderRefusal::OverLimit);
    }
    Ok(())
}

/// A card-safe title for a file: `wanted` when it is plain words within the title's bound, else the file's name
/// when that is, else its kind in words ("A PDF"). Never a hex token, never markup.
pub fn file_title(wanted: Option<&str>, name: &str, mime: &str) -> String {
    let plain = |text: &str| {
        let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
        (render_text_ok(&text, lim::TITLE_MAX, true) && spoken_hex_token(&text).is_none())
            .then_some(text)
    };
    wanted
        .and_then(plain)
        .or_else(|| plain(name))
        .unwrap_or_else(|| {
            let words = file_kind_words(mime);
            let article = if words.starts_with(['a', 'e', 'i', 'o', 'u', 'A', 'E', 'I', 'O', 'U'])
                && words != "SVG drawing"
            {
                "An"
            } else {
                "A"
            };
            format!("{article} {words}")
        })
}

/// The one line a file's card shows and a reply may say: its kind and size, and the page a PDF opens on
/// (`PDF, 2.1 MB, page 3`).
pub fn file_summary(mime: &str, size: u64, page: Option<u32>) -> String {
    let mut summary = format!("{}, {}", file_kind_words(mime), file_size_words(size));
    if let Some(page) = page {
        summary.push_str(&format!(", page {page}"));
    }
    summary
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{validate_render, RenderComponentKind, RenderData};
    use serde_json::json;

    const SHA: &str = "9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08";

    fn spec() -> FileSpec {
        FileSpec {
            title: "Floor plan".into(),
            summary: file_summary("application/pdf", 2_200_000, Some(3)),
            name: "floor-plan.pdf".into(),
            mime: "application/pdf".into(),
            size: 2_200_000,
            sha256: SHA.into(),
            page: Some(3),
            choices: Vec::new(),
        }
    }

    /// A `file.v1` body lands in its own variant, is bounded, and projects to a card that passes card.v1.
    #[test]
    fn a_file_body_parses_validates_and_projects_to_a_card() {
        let body = serde_json::to_value(spec()).unwrap();
        let data: RenderData = serde_json::from_value(body.clone()).unwrap();
        let RenderData::File(file) = &data else {
            panic!("{data:?}")
        };
        assert_eq!(file, &spec());
        assert_eq!(
            validate_render("render-1", RenderComponentKind::File, &data, None),
            Ok(())
        );
        assert_eq!(
            validate_render("render-1", RenderComponentKind::Card, &data, None),
            Err(RenderRefusal::ShapeMismatch)
        );
        assert_eq!(crate::validate_card_at(&file_card(file)), Ok(()));
        assert_eq!(file.summary, "PDF, 2.1 MB, page 3");
        // closed: an extra field is no body at all
        let mut extra = body;
        extra["path"] = json!("/srv/files/floor-plan.pdf");
        assert!(serde_json::from_value::<RenderData>(extra).is_err());
    }

    #[test]
    fn a_file_body_out_of_bounds_is_refused() {
        let refused = |file: FileSpec| {
            validate_render(
                "render-1",
                RenderComponentKind::File,
                &RenderData::File(file),
                None,
            )
        };
        let mut folder = spec();
        folder.name = "docs/floor-plan.pdf".into();
        assert_eq!(refused(folder), Err(RenderRefusal::BadText));
        let mut sha = spec();
        sha.sha256 = SHA.to_uppercase();
        assert_eq!(refused(sha), Err(RenderRefusal::BadEnvelope));
        let mut mime = spec();
        mime.mime = "PDF".into();
        assert_eq!(refused(mime), Err(RenderRefusal::BadEnvelope));
        let mut big = spec();
        big.size = FILE_MAX_BYTES_CEILING + 1;
        assert_eq!(refused(big), Err(RenderRefusal::OverLimit));
        let mut page = spec();
        page.page = Some(0);
        assert_eq!(refused(page), Err(RenderRefusal::BadEnvelope));
        let mut hex = spec();
        hex.title = format!("Shot {}", &SHA[..12]);
        assert!(refused(hex).is_err(), "a hex title is never shown");
    }

    fn choice(name: &str, mime: &str) -> FileChoice {
        FileChoice {
            name: name.into(),
            folder: "Documents/Taxes".into(),
            mime: mime.into(),
            size: 14 * 1024,
            sha256: SHA.into(),
        }
    }

    /// A find's chooser rides `file.v1` as its appended `choices`: bounded, closed, absent from the
    /// wire when empty (so a plain file's body is byte-for-byte what it was), and projected to a card that lists
    /// the choices and says where to choose.
    #[test]
    fn a_chooser_body_is_bounded_and_projects_to_a_list_card() {
        let plain = serde_json::to_value(spec()).unwrap();
        assert!(
            plain.get("choices").is_none(),
            "an empty chooser is not on the wire"
        );
        let mut chooser = spec();
        chooser.title = "Which file did you mean?".into();
        chooser.choices = vec![
            choice("floor-plan.pdf", "application/pdf"),
            choice("floor plan old.pdf", "application/pdf"),
            choice(&format!("{}.png", &SHA[..16]), "image/png"),
        ];
        let data = RenderData::File(chooser.clone());
        assert_eq!(
            validate_render("render-1", RenderComponentKind::File, &data, None),
            Ok(())
        );
        let card = file_card(&chooser);
        let PanelBlock::List(list) = &card.blocks[0] else {
            panic!("{card:?}")
        };
        let labels: Vec<&str> = list.rows.iter().map(|r| r.label.as_str()).collect();
        assert_eq!(labels, ["floor-plan.pdf", "floor plan old.pdf", "An image"]);
        assert_eq!(card.note.as_deref(), Some(FILE_CHOICES_NOTE));
        assert_eq!(crate::validate_card_at(&card), Ok(()));
        let round: FileSpec =
            serde_json::from_value(serde_json::to_value(&chooser).unwrap()).unwrap();
        assert_eq!(round, chooser);

        let refused = |file: FileSpec| {
            validate_render(
                "render-1",
                RenderComponentKind::File,
                &RenderData::File(file),
                None,
            )
        };
        let mut four = chooser.clone();
        four.choices.push(choice("d.pdf", "application/pdf"));
        assert_eq!(refused(four), Err(RenderRefusal::OverLimit));
        let mut folder = chooser.clone();
        folder.choices[0].name = "Taxes/floor-plan.pdf".into();
        assert_eq!(refused(folder), Err(RenderRefusal::BadText));
        let mut climb = chooser.clone();
        climb.choices[0].folder = "Documents/../.ssh".into();
        assert_eq!(refused(climb), Err(RenderRefusal::BadText));
        let mut sha = chooser.clone();
        sha.choices[1].sha256 = "x".into();
        assert_eq!(refused(sha), Err(RenderRefusal::BadEnvelope));
        let mut extra = serde_json::to_value(&chooser).unwrap();
        extra["choices"][0]["path"] = json!("/srv/files/floor-plan.pdf");
        assert!(serde_json::from_value::<RenderData>(extra).is_err());
    }

    #[test]
    fn titles_and_summaries_are_card_safe_words() {
        assert_eq!(
            file_title(Some("  The  plan "), "x.pdf", "application/pdf"),
            "The plan"
        );
        assert_eq!(file_title(None, "plan.pdf", "application/pdf"), "plan.pdf");
        // a name that is a hash is never a title; the kind in words is
        assert_eq!(
            file_title(None, &format!("{}.png", &SHA[..16]), "image/png"),
            "An image"
        );
        assert_eq!(
            file_title(Some("<b>"), "a<b.pdf", "application/pdf"),
            "A PDF"
        );
        assert_eq!(file_size_words(512), "512 bytes");
        assert_eq!(file_size_words(14 * 1024), "14 KB");
        assert_eq!(file_size_words(2_200_000), "2.1 MB");
        assert_eq!(file_summary("image/png", 2048, None), "image, 2.0 KB");
        assert_eq!(file_kind_words("text/x-rust"), "source file");
        assert!(is_sha256_hex(SHA));
        assert!(!is_sha256_hex(&SHA[1..]));
    }
}
