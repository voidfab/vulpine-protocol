//! The environment variables a person can set for the `vulpine` command, for `vulpine --help`. `tests/help_and_version.rs`
//! holds the list to the names the command's own readers spell.

pub const USAGE: &str = "environment (every one is optional; a flag wins over its variable):

  HOME                        the config folder is ~/.config/vulpine (tools.toml, tool-index.json), the state folder
                              ~/.local/state/vulpine (receipts, this device's session)
  PATH                        where vulpine-<word> programs are found last, and bun
  VULPINE_TOOL_RECEIPTS_PATH  the receipts file `tool run` and `mcp serve` append to and `tool prune` reads (default
                              tool-receipts.jsonl in the state folder).
                              Under /Volumes no receipts are written: a gateway reads none from there
  VULPINE_MCP_DOOR            1 lets `mcp serve` start without --enable
  VULPINE_BUN                 the bun that runs a pi_extension tool in `tool check` (default: bun on PATH)
  VULPINE_REPO                a checkout whose TypeScript runner and pack catalog `tool check` and `pack` use
  VULPINE_MODELS_DIR          the models folder (default ~/Library/Application Support/Vulpine/models)
  VULPINE_PREFIX              where `models --layout manifest` writes (default HOME)
  HF_HUB_CACHE, HF_HOME       the Hugging Face cache `models fetch` reuses files from

  Read only by a Vulpine Gateway install:
  VULPINE_ARCHIVE             the archive folder an archive: model source is under
  VULPINE_CONFIG              the config file that may name that folder
  VULPINE_TTS_DEVICE          cpu runs `voice serve` without the GPU";
