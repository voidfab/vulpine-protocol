//! See docs/contracts/page.v1.md: the body of `page.v1`, a web page the gateway names from its own
//! registry (`[panels.pages]`), its bounds and the card a frontend that cannot host a web page is sent.
//!
//! The brain never sends a URL: it names a page (`pi_show_page {name}`) or the operator says one of its aliases (the
//! `show_page` verb), and the gateway fills the URL from its registry. The body is closed, so a frontend reads only
//! fields the gateway checked.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::{
    render_limits as lim, validate_card_at, CardSpec, PanelBlock, RenderRefusal, TextBlock,
};

/// The render kind id of a named web page.
pub const PAGE_KIND: &str = "page.v1";
/// A page name's characters (`retro-weather`).
pub const PAGE_NAME_MAX: usize = 40;
/// A page URL's characters.
pub const PAGE_URL_MAX: usize = 512;
/// The note on a page's card projection: what a frontend that cannot host a web page says in its panel.
pub const PAGE_CARD_NOTE: &str =
    "A web page; this panel cannot show web pages. It shows in Vigil and the Glyph.";

/// The body of `page.v1`. `name` is the registry's name for the page; `title` and `summary` are card.v1's
/// (the summary is the one line a frontend that cannot host the page shows); `url` is the registry's `https` URL, the
/// only address a frontend loads.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct PageSpec {
    pub name: String,
    pub title: String,
    pub summary: String,
    pub url: String,
}

/// Whether `name` is a page name: a lowercase letter, then lowercase letters, digits and `-`, at most
/// [`PAGE_NAME_MAX`] characters.
pub fn page_name_ok(name: &str) -> bool {
    let mut bytes = name.bytes();
    name.len() <= PAGE_NAME_MAX
        && bytes.next().is_some_and(|b| b.is_ascii_lowercase())
        && bytes.all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

/// Whether `url` is a page URL a frontend may load: `https://` (lowercase), a host of letters, digits, `.`, `-` and
/// an optional `:port` (no user or password), then printable ASCII with no space, quote or markup, at most
/// [`PAGE_URL_MAX`] characters.
pub fn page_url_ok(url: &str) -> bool {
    let Some(rest) = url.strip_prefix("https://") else {
        return false;
    };
    let host_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let authority = &rest[..host_end];
    let (host, port) = match authority.split_once(':') {
        Some((h, p)) => (h, Some(p)),
        None => (authority, None),
    };
    let host_ok = !host.is_empty()
        && !host.starts_with(['.', '-'])
        && !host.ends_with(['.', '-'])
        && !host.contains("..")
        && host
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-.".contains(&b));
    let port_ok = port.is_none_or(|p| {
        !p.is_empty()
            && p.bytes().all(|b| b.is_ascii_digit())
            && !matches!(p.parse::<u16>().ok(), None | Some(0))
    });
    let tail_ok = rest[host_end..]
        .bytes()
        .all(|b| b.is_ascii_graphic() && !b"\"'<>`\\{}|^".contains(&b));
    url.len() <= PAGE_URL_MAX && host_ok && port_ok && tail_ok
}

/// A page as the card a frontend that draws cards but cannot host a web page shows: its title, its
/// summary as the one text block, and a note that says the panel cannot show web pages and where it shows. Never the
/// URL: a card is plain words.
pub fn page_card(page: &PageSpec) -> CardSpec {
    CardSpec {
        title: page.title.clone(),
        subtitle: None,
        summary: page.summary.clone(),
        flag: None,
        headline: None,
        blocks: vec![PanelBlock::Text(TextBlock {
            text: page.summary.clone(),
        })],
        note: Some(PAGE_CARD_NOTE.to_string()),
    }
}

/// `page.v1`'s bounds: its title and summary as a card's (its projection must pass `validate_card_at`),
/// a page name ([`page_name_ok`]) and an `https` URL ([`page_url_ok`]); a bad name or URL is `bad_envelope`.
pub(crate) fn validate_page(page: &PageSpec) -> Result<(), RenderRefusal> {
    if !page_name_ok(&page.name) || !page_url_ok(&page.url) {
        return Err(RenderRefusal::BadEnvelope);
    }
    if page.title.chars().count() > lim::TITLE_MAX {
        return Err(RenderRefusal::BadText);
    }
    validate_card_at(&page_card(page)).map_err(|(refusal, _)| refusal)
}

// these tests were written with page.v1 (5741cb03e7) but never linked; cargo-shear named the file.
#[cfg(test)]
#[path = "page_tests.rs"]
mod tests;
