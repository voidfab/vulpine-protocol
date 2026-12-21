//! Operator-activated web links beside passive cards.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::{validate_card_at, CardSpec, ListBlock, ListRow, PanelBlock, RenderRefusal};

/// The negotiated render kind for a list of links.
pub const LINKS_KIND: &str = "links.v1";
/// The most rows in one link panel.
pub const LINKS_ITEMS_MAX: usize = 12;
/// A destination is never truncated to fit this byte bound.
pub const LINKS_URL_MAX: usize = 2048;

/// A row's label and optional external destination; without one it is plain text.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct LinkItem {
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub detail: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub url: Option<String>,
}

/// A link panel. Merely receiving or rendering it never opens a destination.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct LinksSpec {
    pub title: String,
    pub summary: String,
    pub items: Vec<LinkItem>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub more: Option<u32>,
}

/// Whether a destination is an explicit HTTP(S) link with a DNS name and no credentials or ambiguous syntax.
///
/// This does not resolve DNS or fetch anything. A browser is opened only by a separate operator activation.
/// Literal addresses, local-name suffixes and single-label names are not offered as external feed links.
pub fn link_url_ok(url: &str) -> bool {
    let Some(rest) = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))
    else {
        return false;
    };
    if url.len() > LINKS_URL_MAX
        || !url
            .bytes()
            .all(|b| b.is_ascii_graphic() && !b"\"'<>`\\{}|^".contains(&b))
    {
        return false;
    }
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let host = match authority.split_once(':') {
        Some((host, port))
            if port.bytes().all(|b| b.is_ascii_digit())
                && port.parse::<u16>().is_ok_and(|port| port > 0) =>
        {
            host
        }
        Some(_) => return false,
        None => authority,
    };
    if host.len() > 253 || !host.contains('.') {
        return false;
    }
    if ["localhost", "local", "lan", "internal", "home.arpa"]
        .iter()
        .any(|suffix| host == *suffix || host.ends_with(&format!(".{suffix}")))
    {
        return false;
    }
    let labels: Vec<&str> = host.split('.').collect();
    labels.iter().all(|label| {
        !label.is_empty()
            && label.len() <= 63
            && !label.starts_with('-')
            && !label.ends_with('-')
            && label
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
    }) && labels.last().is_some_and(|label| {
        // A numeric-leading final label can be WHATWG legacy IPv4 (for example 127.0.0x1).
        // Restrict the DNS suffix instead of normalizing an address into a different destination.
        label
            .bytes()
            .next()
            .is_some_and(|byte| byte.is_ascii_lowercase())
    })
}

/// The inert fallback, containing labels only and no destination addresses.
pub fn links_card(links: &LinksSpec) -> CardSpec {
    CardSpec {
        title: links.title.clone(),
        subtitle: None,
        summary: links.summary.clone(),
        flag: None,
        headline: None,
        blocks: vec![PanelBlock::List(ListBlock {
            rows: links
                .items
                .iter()
                .map(|item| ListRow {
                    label: item.label.clone(),
                    detail: item.detail.clone(),
                    value: None,
                    unit: None,
                    delta: None,
                    state: None,
                    share: None,
                })
                .collect(),
            more: links.more,
        })],
        note: None,
    }
}

/// Validate the bounded list and every destination before the frame is relayed or drawn.
pub fn validate_links(links: &LinksSpec) -> Result<(), RenderRefusal> {
    if links.items.is_empty() || links.items.len() > LINKS_ITEMS_MAX {
        return Err(RenderRefusal::OverLimit);
    }
    if links
        .items
        .iter()
        .any(|item| item.url.as_deref().is_some_and(|url| !link_url_ok(url)))
    {
        return Err(RenderRefusal::BadEnvelope);
    }
    validate_card_at(&links_card(links)).map_err(|(reason, _)| reason)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn link_destinations_share_the_tool_contract_cases() {
        let cases: Vec<(String, bool)> =
            serde_json::from_str(include_str!("../tests/fixtures/links.v1/urls.json"))
                .expect("link URL cases");
        for (url, allowed) in cases {
            assert_eq!(link_url_ok(&url), allowed, "{url}");
        }
    }

    #[test]
    fn projection_is_passive_and_unsafe_links_are_refused() {
        let mut spec = LinksSpec {
            title: "Unread articles".into(),
            summary: "One unread article.".into(),
            items: vec![LinkItem {
                label: "A new bridge".into(),
                detail: Some("Example News".into()),
                url: Some("https://news.example.org/bridge".into()),
            }],
            more: None,
        };
        validate_links(&spec).expect("bounded links");
        let wire = serde_json::to_string(&links_card(&spec)).unwrap();
        assert!(!wire.contains("https:"));
        spec.items[0].url = Some("javascript:alert(1)".into());
        assert_eq!(validate_links(&spec), Err(RenderRefusal::BadEnvelope));
    }
}
