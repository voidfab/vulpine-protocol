//! The negotiated render-kind registry's closed wire names and traits.

use crate::RenderComponentKind;
use serde_json::json;

#[test]
fn render_kind_ids_are_versioned_and_closed() {
    let ids: Vec<&str> = RenderComponentKind::ALL
        .iter()
        .map(|k| k.as_str())
        .collect();
    assert_eq!(
        ids,
        [
            "bar.v1",
            "sparkline.v1",
            "table.v1",
            "line.v1",
            "heatmap.v1",
            "card.v1",
            "visual.v1",
            "file.v1",
            "page.v1",
            "links.v1"
        ]
    );
    for kind in RenderComponentKind::ALL {
        assert_eq!(serde_json::to_value(kind).unwrap(), json!(kind.as_str()));
        assert_eq!(RenderComponentKind::parse(kind.as_str()), Some(kind));
    }
    assert_eq!(RenderComponentKind::parse("bar"), None);
    assert!(serde_json::from_value::<RenderComponentKind>(json!("pie.v1")).is_err());
    assert!(!RenderComponentKind::Card.downsamples());
    assert!(!RenderComponentKind::Card.is_chart());
    assert!(!RenderComponentKind::Heatmap.downsamples());
    assert!(!RenderComponentKind::Heatmap.is_chart());
    assert!(RenderComponentKind::Line.downsamples());
    assert!(!RenderComponentKind::Bar.downsamples());
    assert!(!RenderComponentKind::Table.is_chart());
}
