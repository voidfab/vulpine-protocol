//! Extension packs, one installable unit for everything a user adds to vulpine (the contract
//! vulpine.extension-pack.v1 is docs/contracts/extension-pack.v1.md).
//! A pack is a signed manifest over carriers that already exist
//! (tool-pack.v1 archives for code, inline files by sha256, hashed assets); no pack runs its own script, only the
//! gateway's closed step set.
//!
//! - `manifest`: the types `extension-pack.toml` and `extension-pack.json` share.
//! - `range`: contract ranges (`>= 1.0, < 2`), semver and the contracts this build speaks.
//! - `validate`: the one validator the CLI and the gateway call; refusals, held components and notes.
//! - `record`: a pack's folder, the reproducible record writer and the tools index's `packs[]` entry.

pub mod manifest;
pub mod range;
pub mod record;
pub mod validate;

pub use manifest::{Component, ExtensionPack, RECORD_FILE, SCHEMA, SOURCE_FILE};
pub use range::{Range, THIS_BUILD_SPEAKS};
pub use record::{build, BuildError, BuildOptions, Built, PackIndexEntry};
pub use validate::{validate, Facts, Held, InlineFiles, Lookup, Mode, Refusal, Report};
