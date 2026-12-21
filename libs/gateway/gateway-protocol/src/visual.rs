//! (docs/contracts/visual.v1.md): the body of `visual.v1`, a script visual, its envelope bounds and
//! the card a frontend that draws no scripts is sent.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::{validate_card_at, CardSpec, PanelBlock, RenderRefusal, TextBlock};

/// A script's bytes (a gateway crate's `SCRIPT_MAX_BYTES`; the gateway's tests hold the two equal).
pub const VISUAL_SCRIPT_MAX: usize = 6 * 1024;

/// (docs/contracts/visual.v1.md): the body of `visual.v1`, a
/// script visual. `title` and `summary` are card.v1's (the summary is the
/// one line the reply says aloud, and what a frontend that cannot run the
/// script shows); `script` is the Luau program, checked by the gateway's
/// sandbox (a gateway crate) before any frontend sees it.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct VisualSpec {
    pub title: String,
    pub summary: String,
    pub script: String,
}

/// A visual as the card a frontend that draws cards but no
/// scripts shows: its title, its summary as the one text block, and a note
/// that says where it draws in full.
pub fn visual_card(visual: &VisualSpec) -> CardSpec {
    CardSpec {
        title: visual.title.clone(),
        subtitle: None,
        summary: visual.summary.clone(),
        flag: None,
        headline: None,
        blocks: vec![PanelBlock::Text(TextBlock {
            text: visual.summary.clone(),
        })],
        note: Some(VISUAL_CARD_NOTE.to_string()),
    }
}

/// The note on a visual's card projection.
pub const VISUAL_CARD_NOTE: &str =
    "An interactive visual; it draws in full in the conversation window.";

/// `visual.v1`'s envelope bounds: its title and summary as a
/// card's (its projection must pass `validate_card_at`), and a script of
/// 1..=`VISUAL_SCRIPT_MAX` bytes with no NUL. The script itself is the
/// gateway sandbox's to judge.
pub(crate) fn validate_visual(visual: &VisualSpec) -> Result<(), RenderRefusal> {
    validate_card_at(&visual_card(visual)).map_err(|(refusal, _)| refusal)?;
    if visual.script.trim().is_empty() {
        return Err(RenderRefusal::Empty);
    }
    if visual.script.len() > VISUAL_SCRIPT_MAX {
        return Err(RenderRefusal::OverLimit);
    }
    if visual.script.contains('\0') {
        return Err(RenderRefusal::BadText);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{validate_render, RenderComponentKind, RenderData};
    use serde_json::json;

    /// A `visual.v1` body lands in its own variant, is bounded
    /// like a card's envelope, and projects to a card that passes card.v1.
    #[test]
    fn a_visual_body_parses_validates_and_projects_to_a_card() {
        let body = json!({
            "title": "Latency by region",
            "summary": "us-east is slowest at 182 ms.",
            "script": "return ui.text 'hi'"
        });
        let data: RenderData = serde_json::from_value(body.clone()).unwrap();
        let RenderData::Visual(visual) = &data else {
            panic!("{data:?}")
        };
        assert_eq!(
            validate_render("render-1", RenderComponentKind::Visual, &data, None),
            Ok(())
        );
        assert_eq!(
            validate_render("render-1", RenderComponentKind::Card, &data, None),
            Err(RenderRefusal::ShapeMismatch)
        );
        let card = visual_card(visual);
        assert_eq!(validate_card_at(&card), Ok(()));
        assert_eq!(card.summary, visual.summary);
        let refused = |visual: VisualSpec| {
            validate_render(
                "render-1",
                RenderComponentKind::Visual,
                &RenderData::Visual(visual),
                None,
            )
        };
        let mut long = visual.clone();
        long.script = "x".repeat(VISUAL_SCRIPT_MAX + 1);
        assert_eq!(refused(long), Err(RenderRefusal::OverLimit));
        let mut empty = visual.clone();
        empty.script = "  ".into();
        assert_eq!(refused(empty), Err(RenderRefusal::Empty));
        let mut markup = visual.clone();
        markup.title = "a < b".into();
        assert_eq!(refused(markup), Err(RenderRefusal::BadText));
        // An extra field is not a visual (closed), and no other body takes it.
        let mut extra = body;
        extra["height"] = json!(200);
        assert!(serde_json::from_value::<RenderData>(extra).is_err());
    }
}
