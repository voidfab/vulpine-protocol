# panel-card.v1: golden and invalid cards

Contract: `docs/contracts/panel-card.v1.md`. Types: `CardSpec`, `PanelBlock`,
`PanelBlockKind` and the block types in a gateway crate
(ts-rs bindings in `packages/protocol/src/generated/`).

Every card here is synthetic: no household data, no names, nothing copied
from an image.

`golden/*.json` are `card.v1` bodies (what the brain or a tool fills): one
card per block kind, the forecast card and a four-block card. Each must
deserialize as a `CardSpec`, round-trip without losing or inventing a
member, and pass `validate_card_at`. Wrapped in a `render` frame of kind
`card.v1`, each must land in `RenderData::Card`.

`invalid/*.json` are `{refusal, at, card}`: the card must be refused with
that closed reason at that path. A card that does not deserialize (an
unknown block type, an unknown field, a missing field) is `shape_mismatch`,
and `card_shape_at` names the path.

`cargo test -p vulpine-protocol panel_card` runs both sets.

are the cards the tools that fill their own panels build
from synthetic inputs (the brain's catalog, inputs
in `panels-fixtures.ts`): the forecast, the current weather and the fleet. The
tool tests pin each card member for member (`bun test panels.test.ts` in
the extension); the gateway's producer tests (`cargo test -p vulpine-voice-gateway
render_producer`) route each one and validate it, so one card is proved in both
languages.

`hellos/*.json` are the frontends' real hellos as their Client
Core sends them (`client` and `capabilities`): `glyph.json` (the options
the Mac apps passes) and `vigil.json` (the web frontend).
the Mac apps and the web frontend
build the hello and fail when it no longer matches, byte for byte (the failure shows the
new bytes to pin); the gateway's panel
acceptance test (`cargo test -p vulpine-voice-gateway glyph_panel_acceptance`)
binds with these bytes, so a card is proved against what each frontend really
declares.
