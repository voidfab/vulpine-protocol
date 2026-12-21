//! `page.v1`'s body, bounds and card projection.

use super::*;
use crate::{validate_card_at, validate_render, RenderComponentKind, RenderData};
use serde_json::json;

fn retro() -> PageSpec {
    PageSpec {
        name: "retro-weather".to_string(),
        title: "Retro weather".to_string(),
        summary: "The Weather Channel's RetroCast, live.".to_string(),
        url: "https://weather.com/retro/".to_string(),
    }
}

/// The kind is in the registry by its wire id, and its body lands in its own variant.
#[test]
fn page_kind_parses_and_its_body_lands_in_the_page_variant() {
    assert_eq!(
        RenderComponentKind::parse("page.v1"),
        Some(RenderComponentKind::Page)
    );
    assert!(RenderComponentKind::ALL.contains(&RenderComponentKind::Page));
    let body = serde_json::to_value(retro()).unwrap();
    let data: RenderData = serde_json::from_value(body).unwrap();
    assert!(matches!(data, RenderData::Page(_)), "{data:?}");
    assert_eq!(
        validate_render("page", RenderComponentKind::Page, &data, None),
        Ok(())
    );
}

/// An unknown field is refused (the body is closed), so a frontend never reads a field the gateway did not check.
#[test]
fn a_page_body_is_closed() {
    let mut body = serde_json::to_value(retro()).unwrap();
    body["sandbox"] = json!("allow-top-navigation");
    assert!(serde_json::from_value::<PageSpec>(body).is_err());
}

#[test]
fn only_an_https_url_with_a_plain_host_passes() {
    for url in [
        "https://weather.com/retro/",
        "https://example.org",
        "https://example.org:8443/a?b=c#d",
    ] {
        assert!(page_url_ok(url), "{url}");
    }
    for url in [
        "http://weather.com/retro/",
        "javascript:alert(1)",
        "data:text/html,hi",
        "file:///etc/passwd",
        "https://",
        "https:///path",
        "https://user:pw@example.org/",
        "https://exa mple.org/",
        "https://example.org/\u{7}",
        "https://example.org/\"onload",
        "https://example.org/<x>",
        "HTTPS://example.org/",
    ] {
        assert!(!page_url_ok(url), "{url}");
    }
    let long = format!("https://example.org/{}", "a".repeat(PAGE_URL_MAX));
    assert!(!page_url_ok(&long));
}

#[test]
fn a_page_name_is_a_short_lowercase_slug() {
    for name in ["retro-weather", "a", "radar2"] {
        assert!(page_name_ok(name), "{name}");
    }
    for name in [
        "",
        "Retro",
        "2radar",
        "-x",
        "retro weather",
        "retro_weather",
        &"a".repeat(PAGE_NAME_MAX + 1),
    ] {
        assert!(!page_name_ok(name), "{name}");
    }
}

/// Each bound is refused before relay with its closed word.
#[test]
fn validate_refuses_each_bound() {
    let check = |page: PageSpec| {
        validate_render(
            "page",
            RenderComponentKind::Page,
            &RenderData::Page(page),
            None,
        )
    };
    assert_eq!(check(retro()), Ok(()));
    let mut bad = retro();
    bad.url = "http://weather.com/retro/".to_string();
    assert_eq!(check(bad), Err(RenderRefusal::BadEnvelope));
    let mut bad = retro();
    bad.name = "Retro Weather".to_string();
    assert_eq!(check(bad), Err(RenderRefusal::BadEnvelope));
    let mut bad = retro();
    bad.title = "<b>retro</b>".to_string();
    assert_eq!(check(bad), Err(RenderRefusal::BadText));
    let mut bad = retro();
    bad.summary = String::new();
    assert!(check(bad).is_err());
    // a page body under another kind is a shape mismatch
    assert_eq!(
        validate_render(
            "page",
            RenderComponentKind::Card,
            &RenderData::Page(retro()),
            None
        ),
        Err(RenderRefusal::ShapeMismatch)
    );
}

/// A frontend that cannot host a web page gets a card that says so, and the card passes card.v1.
#[test]
fn a_page_projects_to_a_card_that_says_where_it_shows() {
    let card = page_card(&retro());
    assert_eq!(card.title, "Retro weather");
    assert_eq!(card.note.as_deref(), Some(PAGE_CARD_NOTE));
    assert!(validate_card_at(&card).is_ok());
    // never the URL on the card: a card is plain words
    assert!(!serde_json::to_string(&card).unwrap().contains("https://"));
}
