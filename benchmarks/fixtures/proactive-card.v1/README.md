# proactive-card.v1 — golden instances

Contract: `docs/contracts/proactive-card.v1.md`. Types: `ProactiveCard`,
`ProactiveCardKind`, `ProactiveCardAction`, `ProactiveCardVerb` in
a gateway crate (ts-rs bindings in `packages/protocol/src/generated/`).

`golden/*.json` must deserialise and pass `ProactiveCard::validate()`;
`invalid/*.json` must deserialise (or not) and FAIL validation for the reason
in the filename. `cargo test -p vulpine-protocol proactive_card` runs both
sets; a non-Rust surface (Admin, the puck bridge) validates against the same
files.
