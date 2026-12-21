//! The disk rows a fleet host carries: retired folders and archive drive (moved out of `lib.rs`).

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::AdminDecimalU64;

/// The dated folders `[retention]` moved files into, on one host.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminDiskRetired {
    /// Bytes on disk under the dated folders.
    pub bytes: AdminDecimalU64,
    pub folders: u32,
    /// The oldest and newest folder's date (`2026-10-12`).
    pub oldest: Option<String>,
    pub newest: Option<String>,
    /// The probe's walk ran out of its budget: `bytes` is a floor.
    #[serde(default)]
    pub partial: bool,
}

/// The archive drive `[retention] archive_root` names, on one host: whether it is mounted, how
/// much room its volume has, and what the folders retention fills hold (`retired/<date>/`, `retired-apps/`,
/// `previous/`, `retired-sessions/<date>/`).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminDiskArchive {
    /// The configured folder.
    pub root: String,
    /// The folder is there (the volume is mounted); false: nothing below it is read.
    pub mounted: bool,
    /// Bytes free and the size of the volume the folder is on; absent when it is not mounted.
    pub free_bytes: Option<AdminDecimalU64>,
    pub size_bytes: Option<AdminDecimalU64>,
    /// Bytes on disk and files under the archive's folders.
    pub bytes: AdminDecimalU64,
    pub files: AdminDecimalU64,
    /// The oldest and newest dated folder (`2026-10-12`) in `retired/` and `retired-sessions/`.
    pub oldest: Option<String>,
    pub newest: Option<String>,
    /// The probe's walk ran out of its budget: `bytes` and `files` are floors.
    #[serde(default)]
    pub partial: bool,
}
