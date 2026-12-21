//! `libs/gateway/gateway-protocol-ts/src/wire.ts` equals what `vulpine_protocol::offered` renders today.
//!
//! The TypeScript Client Core and the satellite bridge read the protocol versions and the offered-controls tables
//! from that file; the Rust client reads the same tables from this crate. Nobody mirrors them by hand. A change to
//! the tables or the versions fails here until the file is blessed:
//!
//! ```text
//! VULPINE_BLESS_WIRE_TS=1 cargo test -p vulpine-protocol --test wire_ts_in_sync
//! ```
//!
//! Through (a synced copy on a build host), pass `--env VULPINE_BLESS_WIRE_TS=1
//! --export-bindings <dir>`: the bless writes into the copy's `.ts-export/wire-ts/wire.ts`, the tool copies it back
//! to `<dir>/wire-ts/wire.ts`, and you copy that file to `libs/gateway/gateway-protocol-ts/src/wire.ts`.

use std::path::PathBuf;

use vulpine_protocol::offered::{render_wire_ts, WIRE_TS_PATH};

fn checked_in() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(WIRE_TS_PATH)
}

/// Where a bless writes: remote_cargo's `.ts-export` copy-back folder when the run has one, else the repo.
fn bless_path() -> Option<PathBuf> {
    std::env::var_os("VULPINE_BLESS_WIRE_TS")?;
    let export = std::env::var_os("TS_RS_EXPORT_DIR").map(PathBuf::from);
    Some(match export {
        Some(export) if export.file_name().is_some_and(|name| name == ".ts-export") => {
            export.join("wire-ts").join("wire.ts")
        }
        _ => checked_in(),
    })
}

#[test]
fn wire_ts_in_sync() {
    let rendered = render_wire_ts();
    if let Some(path) = bless_path() {
        std::fs::create_dir_all(path.parent().expect("a parent")).expect("create the folder");
        std::fs::write(&path, rendered).expect("write wire.ts");
        return;
    }
    let text = std::fs::read_to_string(checked_in()).unwrap_or_default();
    assert!(
        text == rendered,
        "libs/gateway/gateway-protocol-ts/src/wire.ts is stale (or missing).\nRun: VULPINE_BLESS_WIRE_TS=1 cargo test -p vulpine-protocol \\
         --test wire_ts_in_sync (through remote_cargo.py: --env VULPINE_BLESS_WIRE_TS=1 --export-bindings <dir>, \\
         then copy <dir>/wire-ts/wire.ts to libs/gateway/gateway-protocol-ts/src/wire.ts)"
    );
}
