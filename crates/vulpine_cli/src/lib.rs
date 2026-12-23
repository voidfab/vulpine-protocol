//! The `vulpine` command's library. The binary (`src/main.rs`) is a thin argv layer over these modules.
//!
//! - **Tools** (tool.v1): the `tool.toml` manifest and its lint (`manifest`, `lint`), the call
//!   decode, the declaration's price, the golden calls and the semver bump behind `vulpine tool check`; the tool index
//!   and its read verbs (`tool_index`, `tool_verbs`); `vulpine tool run` and its receipt (`tool_run`, `receipt`); the
//!   tools policy file `tools.toml` (`tool_policy`); `adopt`, `tool_prune` and the MCP stdio door (`mcp_serve`).
//! - **Tool packs** (`docs/contracts/tool-pack.v1.md`): the archive a user downloads (`pack`), every install-time check
//!   (`pack_verify`) and the strict ustar both share (`ustar`).
//! - **Extension packs** (`docs/contracts/extension-pack.v1.md`): `vulpine pack check|build` (`ext_pack_verbs`) offline,
//!   and the verbs that ask a running gateway (`ext_pack_gateway`).
//! - **Models**: the pins and where each file lives (`models`), the fetch (`models_fetch`), its progress stream
//!   (`models_stream`), the dry run (`models_plan`), a paired gateway's models (`models_reach`) and the verbs
//!   (`models_verbs`).
//! - **Messages**: the gateway's message book (`messages_verbs`) and this machine as a device on it (`messages_client`).
//! - **Audio and voice**: spectrograms, captions and edit lists (`audio_verbs`, `audio_views`), voice identity files
//!   (`voice_identity`, `voice_identity_verbs`).
//!
//! `vulpine setup`, `vulpine voice serve` and `vulpine cutoff` come with a Vulpine Gateway install: here `gateway_verbs`
//! answers them with exit 69 and says so. Any other word runs the extension `vulpine-<word>` found beside the binary, in
//! the state root's `bin` or on `PATH` (`dispatch`).

pub mod adopt;
pub mod audio_verbs;
pub mod audio_views;
pub mod best_effort;
pub mod bump;
pub mod check;
mod child_run;
pub mod decode;
pub mod dispatch;
pub mod env_help;
pub mod ext_pack_gateway;
pub mod ext_pack_verbs;
pub mod float_cast;
pub mod gateway_verbs;
pub mod golden;
pub mod lint;
pub mod manifest;
pub mod mcp_serve;
pub mod messages_client;
pub mod messages_verbs;
pub mod models;
pub mod models_fetch;
pub mod models_plan;
pub mod models_reach;
pub mod models_stream;
pub mod models_verbs;
pub mod pack;
pub mod pack_verbs;
pub mod pack_verify;
pub mod price;
pub mod receipt;
pub mod runner;
pub mod safe_io;
mod shape;
pub mod tool_index;
pub mod tool_policy;
pub mod tool_prune;
pub mod tool_run;
pub mod tool_verbs;
pub mod ustar;
pub mod voice_identity;
pub mod voice_identity_verbs;
