//! The owner receipt on disk, so a restarted Rust shell
//! resumes the owner it was admitted as instead of binding fresh (the
//! TypeScript Core keeps it in its ownerStore the same way).
//!
//! One file per client name under the XDG state root
//! (`~/.local/state/vulpine/clients/<client>/owner.json`, the protocol crate's
//! vulpine roots), mode 0600 in a 0700 folder, written whole and renamed into
//! place (`create_new` on the staged file, so no link is followed). A file
//! another user could read is never trusted: `load` refuses a receipt whose
//! mode grants anything to the group or others, and never reads one through a
//! symlink. The file names
//! the gateway URL it was admitted by; a receipt for another gateway is not
//! offered to this one.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use serde::{Deserialize, Serialize};
use vulpine_protocol::ClientOwnerReceipt;

static STAGE_SEQ: AtomicU64 = AtomicU64::new(0);

/// The file's name inside the client's folder.
pub const OWNER_FILE: &str = "owner.json";
/// The folder under the state root that holds one folder per client name.
pub const CLIENTS_DIR: &str = "clients";

const VERSION: u32 = 1;
/// A receipt file is a few hundred bytes; anything larger is not one.
const MAX_FILE_BYTES: u64 = 4096;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OwnerStoreError {
    /// The client name is not 1 to 64 of `[A-Za-z0-9._-]` (it names a folder).
    InvalidClientName,
    /// The file grants access beyond its owner (the mode, e.g. 0644).
    NotPrivate {
        mode: u32,
    },
    /// The file is not a receipt this build wrote.
    Malformed,
    /// Persisting needs unix permissions this platform does not have.
    Unsupported,
    Io(String),
}

impl std::fmt::Display for OwnerStoreError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidClientName => f.write_str("the client name cannot name a folder"),
            Self::NotPrivate { mode } => {
                write!(f, "the owner file is readable by others (mode {mode:o})")
            }
            Self::Malformed => f.write_str("the owner file is not a receipt"),
            Self::Unsupported => f.write_str("this platform cannot keep a private owner file"),
            Self::Io(why) => write!(f, "owner file: {why}"),
        }
    }
}

impl std::error::Error for OwnerStoreError {}

fn io(error: std::io::Error) -> OwnerStoreError {
    OwnerStoreError::Io(error.kind().to_string())
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct OwnerFile {
    version: u32,
    gateway_url: String,
    owner: ClientOwnerReceipt,
}

/// Where one client's receipt lives.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OwnerStore {
    path: PathBuf,
}

/// A client name that is safe as one folder name.
pub fn valid_client_name(name: &str) -> bool {
    (1..=64).contains(&name.len())
        && name != "."
        && name != ".."
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
}

/// A gateway URL as the TypeScript Core keys its owner
/// store (`canonicalOwnerGatewayUrl`, the WHATWG href): the scheme and host
/// lower-cased, the scheme's default port dropped, an empty path made `/`. So
/// `ws://127.0.0.1:8780` (vulpine-observe's default) and
/// `ws://127.0.0.1:8780/` (the Glyph's export) name one gateway. `None` for
/// anything but a `ws://` or `wss://` URL with a host and no credentials or
/// fragment; `load` then compares the text as it is.
fn canonical_gateway_url(value: &str) -> Option<String> {
    if value.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return None;
    }
    let (scheme, rest) = value.split_once("://")?;
    let scheme = scheme.to_ascii_lowercase();
    let default_port: u16 = match scheme.as_str() {
        "ws" => 80,
        "wss" => 443,
        _ => return None,
    };
    if rest.contains('#') {
        return None;
    }
    let (authority, tail) = rest.split_at(rest.find(['/', '?']).unwrap_or(rest.len()));
    if authority.contains('@') || authority.contains('\\') {
        return None;
    }
    let (host, port) = if authority.starts_with('[') {
        let end = authority.find(']')?;
        let inside = &authority[1..end];
        if inside.parse::<std::net::Ipv6Addr>().is_err() {
            return None;
        }
        let after = &authority[end + 1..];
        let port = match after {
            "" => None,
            s if s.starts_with(':') => Some(&s[1..]),
            _ => return None,
        };
        (&authority[..=end], port)
    } else {
        match authority.rsplit_once(':') {
            Some((host, port)) => (host, Some(port)),
            None => (authority, None),
        }
    };
    if host.is_empty() || host == "[]" {
        return None;
    }
    let port = match port {
        None | Some("") => None,
        Some(digits) if digits.bytes().all(|b| b.is_ascii_digit()) => {
            let port = digits.parse::<u16>().ok()?;
            if port == 0 {
                return None;
            }
            (port != default_port).then_some(port)
        }
        Some(_) => return None,
    };
    let host = host.to_ascii_lowercase();
    let path = if tail.starts_with('/') {
        tail.to_owned()
    } else {
        format!("/{tail}")
    };
    Some(match port {
        Some(port) => format!("{scheme}://{host}:{port}{path}"),
        None => format!("{scheme}://{host}{path}"),
    })
}

impl OwnerStore {
    /// A store at an explicit file path (its folder is created 0700 on save).
    pub fn at(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }

    /// `<state_root>/clients/<client>/owner.json`.
    pub fn in_state_root(state_root: &Path, client: &str) -> Result<Self, OwnerStoreError> {
        if !valid_client_name(client) {
            return Err(OwnerStoreError::InvalidClientName);
        }
        Ok(Self::at(
            state_root.join(CLIENTS_DIR).join(client).join(OWNER_FILE),
        ))
    }

    /// The store under the vulpine state root (`~/.local/state/vulpine`, or
    /// the old root an install still has; the protocol crate's `roots` decides).
    pub fn for_client(client: &str) -> Result<Self, OwnerStoreError> {
        Self::in_state_root(&vulpine_protocol::roots::state_dir(), client)
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// The receipt this store holds for `gateway_url`; `Ok(None)` when there
    /// is no file or it was admitted by another gateway. The two URLs are
    /// compared canonical (a bare host and its `/` are one
    /// gateway, as the TypeScript reader has it); a URL that is not a
    /// `ws(s)://` one is compared as it is.
    pub fn load(&self, gateway_url: &str) -> Result<Option<ClientOwnerReceipt>, OwnerStoreError> {
        let file = match self.read_private()? {
            Some(file) => file,
            None => return Ok(None),
        };
        let same = match (
            canonical_gateway_url(&file.gateway_url),
            canonical_gateway_url(gateway_url),
        ) {
            (Some(theirs), Some(mine)) => theirs == mine,
            _ => file.gateway_url == gateway_url,
        };
        Ok(same.then_some(file.owner))
    }

    #[cfg(unix)]
    fn read_private(&self) -> Result<Option<OwnerFile>, OwnerStoreError> {
        use std::io::Read;
        use std::os::unix::fs::MetadataExt;
        // Never through a symlink: the link itself is looked at first, and
        // the opened file must be the same inode the look found.
        let seen = match std::fs::symlink_metadata(&self.path) {
            Ok(seen) => seen,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(io(error)),
        };
        if seen.file_type().is_symlink() {
            return Err(OwnerStoreError::Io("the owner file is a symlink".into()));
        }
        if !seen.is_file() {
            return Err(OwnerStoreError::Malformed);
        }
        let mut handle = std::fs::File::open(&self.path).map_err(io)?;
        let meta = handle.metadata().map_err(io)?;
        if meta.ino() != seen.ino() || meta.dev() != seen.dev() {
            return Err(OwnerStoreError::Io(
                "the owner file moved while read".into(),
            ));
        }
        if !meta.is_file() || meta.nlink() != 1 || meta.len() > MAX_FILE_BYTES {
            return Err(OwnerStoreError::Malformed);
        }
        let mode = meta.mode() & 0o777;
        if mode & 0o077 != 0 {
            return Err(OwnerStoreError::NotPrivate { mode });
        }
        let mut bytes = Vec::new();
        handle
            .by_ref()
            .take(MAX_FILE_BYTES + 1)
            .read_to_end(&mut bytes)
            .map_err(io)?;
        if bytes.len() as u64 > MAX_FILE_BYTES {
            return Err(OwnerStoreError::Malformed);
        }
        let file: OwnerFile =
            serde_json::from_slice(&bytes).map_err(|_| OwnerStoreError::Malformed)?;
        if file.version != VERSION {
            return Err(OwnerStoreError::Malformed);
        }
        Ok(Some(file))
    }

    #[cfg(not(unix))]
    fn read_private(&self) -> Result<Option<OwnerFile>, OwnerStoreError> {
        Err(OwnerStoreError::Unsupported)
    }

    /// Keep `owner` (admitted by `gateway_url`) for the next start: written
    /// to a 0600 temporary file beside the target, then renamed over it.
    #[cfg(unix)]
    pub fn save(
        &self,
        gateway_url: &str,
        owner: &ClientOwnerReceipt,
    ) -> Result<(), OwnerStoreError> {
        use std::io::Write;
        use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
        let folder = self.path.parent().ok_or(OwnerStoreError::Malformed)?;
        std::fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(folder)
            .map_err(io)?;
        let folder_meta = std::fs::symlink_metadata(folder).map_err(io)?;
        if folder_meta.file_type().is_symlink() || !folder_meta.is_dir() {
            return Err(OwnerStoreError::Io(
                "the owner folder is not a real directory".into(),
            ));
        }
        let bytes = serde_json::to_vec(&OwnerFile {
            version: VERSION,
            gateway_url: gateway_url.to_owned(),
            owner: owner.clone(),
        })
        .map_err(|_| OwnerStoreError::Malformed)?;
        let seq = STAGE_SEQ.fetch_add(1, Ordering::Relaxed);
        let staged = folder.join(format!(".{OWNER_FILE}.{}.{seq}.tmp", std::process::id()));
        drop(std::fs::remove_file(&staged));
        let written = (|| {
            let mut handle = std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .mode(0o600)
                .open(&staged)?;
            handle.write_all(&bytes)?;
            handle.sync_all()?;
            std::fs::rename(&staged, &self.path)
        })();
        if let Err(error) = written {
            drop(std::fs::remove_file(&staged));
            return Err(io(error));
        }
        Ok(())
    }

    #[cfg(not(unix))]
    pub fn save(
        &self,
        _gateway_url: &str,
        _owner: &ClientOwnerReceipt,
    ) -> Result<(), OwnerStoreError> {
        Err(OwnerStoreError::Unsupported)
    }

    /// Forget the receipt (the gateway refused it on resume).
    pub fn clear(&self) -> Result<(), OwnerStoreError> {
        match std::fs::remove_file(&self.path) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(io(error)),
        }
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    fn receipt(generation: u32) -> ClientOwnerReceipt {
        ClientOwnerReceipt {
            owner_id: "o1".into(),
            resume_token: "tok1".into(),
            lease_generation: generation,
        }
    }

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "vulpine-client-owner-{name}-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn a_saved_receipt_is_private_and_reads_back_for_its_gateway_only() {
        let root = scratch("roundtrip");
        let store = OwnerStore::in_state_root(&root, "tui-phone").unwrap();
        assert_eq!(store.load("ws://g:1").unwrap(), None, "no file yet");
        store.save("ws://g:1", &receipt(3)).unwrap();
        let mode = std::fs::metadata(store.path())
            .unwrap()
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(mode, 0o600);
        let folder = std::fs::metadata(store.path().parent().unwrap())
            .unwrap()
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(folder, 0o700);
        assert_eq!(store.load("ws://g:1").unwrap(), Some(receipt(3)));
        assert_eq!(store.load("ws://other:1").unwrap(), None);
        store.save("ws://g:1", &receipt(4)).unwrap();
        assert_eq!(store.load("ws://g:1").unwrap(), Some(receipt(4)));
        store.clear().unwrap();
        assert_eq!(store.load("ws://g:1").unwrap(), None);
        store.clear().unwrap();
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_receipt_others_can_read_is_refused() {
        let root = scratch("loose");
        let store = OwnerStore::in_state_root(&root, "c").unwrap();
        store.save("ws://g:1", &receipt(1)).unwrap();
        std::fs::set_permissions(store.path(), std::fs::Permissions::from_mode(0o644)).unwrap();
        assert_eq!(
            store.load("ws://g:1"),
            Err(OwnerStoreError::NotPrivate { mode: 0o644 })
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_file_that_is_not_a_receipt_is_malformed_and_a_symlink_is_not_followed() {
        let root = scratch("bad");
        let store = OwnerStore::in_state_root(&root, "c").unwrap();
        std::fs::create_dir_all(store.path().parent().unwrap()).unwrap();
        std::fs::write(store.path(), b"{\"owner\": 1}").unwrap();
        std::fs::set_permissions(store.path(), std::fs::Permissions::from_mode(0o600)).unwrap();
        assert_eq!(store.load("ws://g:1"), Err(OwnerStoreError::Malformed));
        std::fs::remove_file(store.path()).unwrap();
        let elsewhere = root.join("elsewhere.json");
        OwnerStore::at(&elsewhere)
            .save("ws://g:1", &receipt(1))
            .unwrap();
        std::os::unix::fs::symlink(&elsewhere, store.path()).unwrap();
        assert!(matches!(
            store.load("ws://g:1"),
            Err(OwnerStoreError::Io(_))
        ));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_client_name_must_be_one_safe_folder() {
        for bad in ["", ".", "..", "a/b", "tui phone", &"x".repeat(65)] {
            assert_eq!(
                OwnerStore::in_state_root(Path::new("/state"), bad),
                Err(OwnerStoreError::InvalidClientName),
                "{bad:?}"
            );
        }
        let store = OwnerStore::in_state_root(Path::new("/state"), "vulpine-client-rs").unwrap();
        assert_eq!(
            store.path(),
            Path::new("/state/clients/vulpine-client-rs/owner.json")
        );
    }

    /// The canonical form `load` compares (the store's
    /// own behavior is tests/owner_store_canonical.rs, over the public API).
    #[test]
    fn a_gateway_url_is_canonical_as_the_typescript_core_keys_it() {
        for (given, canonical) in [
            ("ws://127.0.0.1:8780", "ws://127.0.0.1:8780/"),
            ("ws://127.0.0.1:8780/", "ws://127.0.0.1:8780/"),
            ("WS://LocalHost:8780/voice", "ws://localhost:8780/voice"),
            ("ws://g:80/x", "ws://g/x"),
            ("wss://g:443", "wss://g/"),
            ("ws://[::1]:8780", "ws://[::1]:8780/"),
            ("ws://[::1]", "ws://[::1]/"),
            ("ws://g:8780?x=1", "ws://g:8780/?x=1"),
        ] {
            assert_eq!(
                canonical_gateway_url(given).as_deref(),
                Some(canonical),
                "{given}"
            );
        }
        for bad in [
            "http://g:1",
            "ws://u@g:1",
            "ws://g:1/#f",
            "ws://:1",
            "ws://g:abc",
            "ws://g:+80",
            "ws://g:70000",
            "g:1",
        ] {
            assert_eq!(canonical_gateway_url(bad), None, "{bad}");
        }
    }
}
