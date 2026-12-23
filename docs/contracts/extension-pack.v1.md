# extension-pack.v1 — one installable unit over the existing carriers: the manifest, its record and the one validator

- Status: **accepted**, version 1.0. Built:
  - the types, the validator, contract ranges and the record writer, in `crates/extension_pack`;
  - `vulpine pack check` and `vulpine pack build`, in `crates/vulpine_cli/src/ext_pack_verbs.rs`, and the gateway-backed
    verbs (`list`, `plan`, `install`, `enable`, `disable`, `update`, `rollback`, `remove`, `receipts`), in
    `crates/vulpine_cli/src/ext_pack_gateway.rs`;
  - the tools index's `packs[]` array, in `crates/vulpine_cli/src/pack.rs`;
  - the Admin protocol and the gateway's pack manager (the gateway: the registry, receipts,
    the closed steps, the second catalog root), behind `[packs] enabled = false`. Its `verify` step runs this
    validator on a built record from a `local` folder.

For the decision, wake and
brain slots, the `inline` component lists
`hardpoint.toml` and, for a process, its command and companion files under `bin/`.
The install plan pins the record bytes; staging checks that digest before
registration. At enable and bind, the gateway checks the component bytes
against the pinned record before probing them. Wake also requires the pack's
`audio_in` permission. Rollback retains the previous version's own record pin;
do not replace a stored record in place to repair a rejected version.

## The folder

| path | what |
|---|---|
| `extension-pack.toml` | the source: the manifest below, with `pending:` hashes and, per component, an optional `from` |
| `extension-pack.json` | the record `vulpine pack build` writes: the same fields, every computable hash filled, no `from` |
| `<component id>/<path>` | each inline file a component lists (a source may read it from `<from>/<path>` instead) |
| `<archive>` | a tool-pack.v1 archive a `tool-pack` component names, when it is present |

`from` is a path relative to the pack's folder, so a first-party source under `packs/<id>/` can name a component where
it lives (`from = "the brain's catalog"`). The build copies every inline file to
`<component id>/<path>` in its out folder (default `<dir>/dist`), so a built folder is self-contained and checks as a
record. A symlink is never read.

## The manifest

The validator holds the manifest's fields to these rules:

| rule | refuses with |
|---|---|
| a field the v1 shape does not name, at any level | `unknown_field:<name>` or `unknown_field:<component>.<name>` |
| `schema` is `vulpine.extension-pack.v1`; `id` is `^[a-z][a-z0-9-]{1,47}$` and not a built-in's (`core`) | `schema`, `id_invalid`, `id_collision:pack` |
| `version`, `min_gateway` are `x.y.z`; `title` 1-48 characters, `summary` 1-200; `license` set | `semver:<field>`, `title`, `summary`, `license` |
| `category`, `publisher` (`first_party`, `local`), `targets`, `requires` tokens, capabilities, `approval` from their closed sets | `category`, `publisher`, `targets`, `requires:<token>`, `capability_unknown`, `approval` |
| `model_load` is `ask` (installing never loads a model) | `model_load` |
| every `[contracts]` range and `[[depends]]` range is `>= M.m, < N` | `range_invalid:<name>` |
| `[steps]` names only the closed step set; no phase beyond `install`, `enable`, `remove` | `step_not_allowed:<phase>:<step>`, `unknown_field:steps.<phase>` |
| a component's kind is known and its carrier is its kind's | `kind_unknown:<id>`, `carrier:<id>` |
| a component's contract is declared in `[contracts]` with the same range (`none` only for a `model`) | `contract_not_declared:<id>`, `contract_missing:<id>` |
| a `local` pack reuses no bundled catalog id | `id_collision:<id>` |
| a `pi_extension` is never in a `local` pack, targets `pane` (with `pane_hosts` in `targets`) or `brain` | `pi_extension_in_local_pack:<id>`, `target:<id>`, `target_undeclared:<id>` |
| with `audio_in` in the pack's capabilities, every hardpoint, helper and engine is `local_only` | `audio_in_not_local_only:<id>` |
| a `voice` is `consent = "required"` and `local_only` | `voice_consent:<id>` |
| an asset has `bytes`, `license`, sources (`https://<fetch_host>/…`, `reach:fleet`, `hf-cache`) and `blake3` with a `reach:` source | `asset_bytes`, `asset_license`, `asset_sources`, `source_form`, `fetch_host_undeclared:<id>:<host>`, `asset_blake3` |
| a tool-pack component names `<…>.tar.gz` and its sha256 | `archive:<id>`, `hash_form:<id>.sha256` |
| hashes are `sha256:<64 hex>` (or `blake3:`), or `pending:ci` / `pending:owner` | `hash_form:<id>/<path>` |
| an inline file is present (when its hash is stated), matches its sha256, is under 1 MiB, is not a Mach-O; a pack's inline files under 8 MiB | `file_missing`, `file_sha256_mismatch`, `inline_file_too_large`, `inline_macho`, `inline_pack_too_large` |
| a record carries no `from` | `from_in_record:<id>` |

A component this build cannot open installs `held`, never half working: a contract outside
`THIS_BUILD_SPEAKS` (`contract_unsupported`), the kinds `avatar`, `look`
and `herdr_plugin`, and a brain-side `pi_extension`. A first-party component whose id is still in the bundled catalog
gets a note.

## `vulpine pack check` and `vulpine pack build`

```text
vulpine pack check <dir|extension-pack.toml|extension-pack.json> [--catalog <repo>] [--json]
vulpine pack build <dir> [--out <folder>] [--url-base <url>] [--catalog <repo>] [--json]
```

- `check` runs the validator on a source or a record and its folder. The report, `vulpine.extension-pack-check.v1`,
  lists `refusals` (`{reason, subject}`), `held` (`{component, reason, detail}`) and `notes`.
- `build` checks the source, fills every hash it can compute (inline files, an archive present), checks the result as
  a record against the out folder and writes it atomically. The same source gives the same bytes. Its report,
  `vulpine.extension-pack-build.v1`, carries the record's sha256, what is still `pending:` and the `packs[]` entry.
- The bundled catalog's ids come from `--catalog`, else `VULPINE_REPO`, else the checkout holding the folder; without
  one, the collision check is skipped and a note says so.
- Exit codes: 0 ok, 1 refused (or the manifest does not parse), 2 I/O, 64 usage.

## `vulpine pack list`, `plan`, `install` and the rest (the CLI door)

```text
vulpine pack list [--category <c>] [--installed] [--json]
vulpine pack plan <id> [--action install|enable|disable|update|rollback|remove] [--version <x.y.z>] [--json]
vulpine pack install|enable|disable|update|rollback|remove <id> [--version <x.y.z>] [--yes | --confirm <id>@<version>] [--no-wait] [--timeout <s>] [--json]
vulpine pack refresh | receipts [<id>] [--limit <n>] | cancel <job id>
```

These are the gateway's pack manager over its admin socket, with the Admin's own requests (`GetPacks`, `PacksOp`,
`GetPackReceipts`) through admin_core's owner-socket client, so a CLI and the Admin Packs page see one manager, one
set of bounds and one receipt log. They need `[packs] enabled = true`; off, every verb prints `unavailable:
packs_off` and exits 1. `--admin-dir <dir>` names another Admin socket folder.

- `list` prints the built-in `core` row, each installed pack and (without `--installed`) each available one.
- `plan` asks for the plan card and changes nothing (`vulpine.extension-pack-plan.v1`).
- `install`, `enable`, `disable`, `update`, `rollback` and `remove` plan, then apply. They apply only with `--yes`, or
  `--confirm` carrying the card's exact `<id>@<version>` (the same typed confirmation the Admin asks for); otherwise the
  plan is printed, nothing is applied and the exit is 1. An applied verb waits for its job (`--timeout`, default
  300 s; `--no-wait` returns at once) and prints the job and the pack's newest receipt. Install and enable never
  bind a hardpoint. The report is `vulpine.extension-pack-<verb>.v1` with `ok`, `applied`, `plan`, `job`
  and `receipt`.
- `refresh` asks the gateway to fetch and verify the signed index (below). It answers when the cache is in place, so
  `vulpine pack refresh && vulpine pack install <id> --yes` installs from the index. Packs also install from local
  folders (`<state>/packs/local/<id>-<version>/`, as `vulpine pack build --out` writes one).
- Exit codes: 0 ok, 1 refused (a gateway refusal word, `unavailable`, a failed or canceled job, a plan left
  unconfirmed), 2 I/O (no Admin socket, an unreadable answer), 64 usage. JSON when stdout is not a terminal or with
  `--json`, plain lines otherwise.

## The tools index's `packs[]`

`vulpine.tools-index.v1` has an optional `packs` array; an older reader ignores it. Each entry: `id`, `version`,
`category`, `publisher` (`first_party` only; local packs are never listed), `title`, `summary`, `url` (the record's;
its files sit beside it, `<id>/<version>/extension-pack.json` under the release base), `sha256` and `size` of the
record, `min_gateway`, `license`, `capabilities`, `egress`, `approval`. An (id, version) listed twice refuses the
index. A `revoked[]` entry names a pack by its id. The index is signed as tool-pack.v1 signs it.

## The first-party index: location, freshness and the fetch

- **Location.** `[packs] index_url`, default
  `https://github.com/voidfab/vulpine-releases/releases/latest/download/tools-index.v1.json`. The signature is the same
  URL plus `.sig`. A record's `url` must be https on the index's own host (GitHub's release redirect is followed, see
  below); its inline files sit beside it as `<component id>/<path>`.
- **Who signs.** The index carries the tool-pack.v1 signature, checked against the signers the gateway's build pins
  (`crates/vulpine_cli/pins/tools-index.allowed_signers`, a placeholder in this repository; namespace `vulpine-tools-index`). The URL never decides
  trust. CI builds and uploads the index; the signature is the owner's, made on the owner's hardware.
- **HTTP bounds.** https only. A redirect is followed (at most 3) only to the same host, or from `github.com` to
  `objects.githubusercontent.com` or `release-assets.githubusercontent.com`; any other target refuses. At most 1 MiB per
  document (16 KiB for the signature), 10 s per request and 30 s for the whole refresh, no credentials, no cookies.
- **Freshness.** A refresh refuses an index whose `generated_at` is older than the cached one (`index_stale`); the same
  instant is accepted. The Packs view's `index.fresh` is false when the last good refresh is over 7 days old.
- **What a refresh checks, in order.** the index and signature fetch (`index_unreachable`; a 404 signature is
  `index_unsigned`), the signature (`index_signature_invalid`), the index decodes (`index_invalid`), `generated_at`
  (`index_stale`), then each listed pack (at most 16): the record's sha256 and size are the entry's, its id and version
  are the entry's, and each inline file's sha256 is the record's (`index_invalid` on any mismatch). Nothing is cached
  unless all of it passes.
- **The cache.** `<state>/packs/index/` holds `index.json`, `index.sig`, `meta.json` and `store/<id>-<version>/` (the
  record and its inline files). It is written beside the old one and swapped in; the old cache moves to
  `<state>/packs/retired/index-<ms>-<n>`. A refusal leaves the cache as it was.
- **Reading it.** The registry lists each non-revoked cached pack as `available`, `publisher: first_party`. Install,
  update and enable run the same `verify` as for a local pack, which for an index pack first re-checks the cached
  index's signature against the pins, that the pack is listed and not revoked, and that its record is the signed bytes
  (`index_missing`, `index_signature_invalid`, `revoked`, `not_in_index`, `index_mismatch`). A cache edited after the
  refresh therefore cannot install.
- **Not yet.** A `tool-pack` component's archive is not fetched by refresh (it can be large): a pack that carries one
  installs `archive_missing` until archive fetches land. A revoked version that is already installed is not yet
  disabled by a refresh.

## Versions

A v1 reader refuses an unknown field. A pack that needs a new field raises `min_gateway`. A new category, kind or step
is a minor revision of this contract and of `THIS_BUILD_SPEAKS`.

