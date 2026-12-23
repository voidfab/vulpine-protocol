//! The owner-socket client: the Gateway's Admin endpoint as the owner provisioned it, and the
//! camera frame files beside it. Every read opens the parent directory with `O_NOFOLLOW`, checks
//! it is the owner's 0700 directory, and reads the owner and endpoint markers (the owner's 0600
//! regular files with one link) through that open directory; a request is answered only when the
//! endpoint's identity is the same before and after it.

use crate::{
    frames::{frame_file_is_safe, FRAMES_DIR, MAX_FRAME_BYTES},
    markers::{ADMIN_ENDPOINT_MARKER, ADMIN_OWNER_MARKER, ADMIN_OWNER_MARKER_CONTENT},
    socket::{default_admin_socket_path, is_portable_socket_name},
};
use std::io::Read as _;
use std::os::fd::AsFd as _;
use std::os::unix::fs::{MetadataExt as _, PermissionsExt as _};
use std::path::{Path, PathBuf};
use vulpine_protocol::{AdminRequest, AdminResponse};

/// The request transport is this crate's `request_admin_tolerant` (the same transport and checks as
/// `request_admin`, a reply that does not decode whole read row by row).
use super::request_admin_tolerant;

pub struct AuthenticatedAdminEndpoint {
    pub socket_path: PathBuf,
    parent_device: u64,
    parent_inode: u64,
    pub parent_directory: std::fs::File,
}

fn authenticated_admin_endpoint() -> Result<AuthenticatedAdminEndpoint, String> {
    authenticated_admin_endpoint_in(&default_admin_dir()?)
}

/// `<state>/admin`, the default socket's parent.
pub fn default_admin_dir() -> Result<PathBuf, String> {
    default_admin_socket_path()
        .parent()
        .map(Path::to_path_buf)
        .ok_or_else(|| "Admin socket path has no parent".to_string())
}

/// `parent` opened with `O_NOFOLLOW` and checked as the owner's 0700 directory.
pub fn open_owner_only_admin_dir(parent: &Path) -> Result<std::fs::File, String> {
    let opened = rustix::fs::open(
        parent,
        rustix::fs::OFlags::RDONLY
            | rustix::fs::OFlags::DIRECTORY
            | rustix::fs::OFlags::NOFOLLOW
            | rustix::fs::OFlags::CLOEXEC,
        rustix::fs::Mode::empty(),
    )
    .map_err(|error| error.to_string())?;
    let directory = std::fs::File::from(opened);
    let parent_metadata = directory.metadata().map_err(|error| error.to_string())?;
    if !parent_metadata.file_type().is_dir()
        || parent_metadata.uid() != super::effective_uid::effective_uid()
        || parent_metadata.permissions().mode() & 0o7777 != 0o700
    {
        return Err("Admin socket parent must be an owner-only directory".to_string());
    }
    Ok(directory)
}

/// The endpoint the owner and endpoint markers in `parent` name. The default parent is
/// `<state>/admin`, where `admin_socket_path(name)` is `parent/name`; the name check is the same.
pub fn authenticated_admin_endpoint_in(
    parent: &Path,
) -> Result<AuthenticatedAdminEndpoint, String> {
    let directory = open_owner_only_admin_dir(parent)?;
    let parent_metadata = directory.metadata().map_err(|error| error.to_string())?;
    let owner = read_authenticated_admin_marker(
        &directory,
        ADMIN_OWNER_MARKER,
        ADMIN_OWNER_MARKER_CONTENT.len() + 1,
    )?;
    if owner != ADMIN_OWNER_MARKER_CONTENT {
        return Err("Admin owner marker is invalid".to_string());
    }
    let bytes = read_authenticated_admin_marker(&directory, ADMIN_ENDPOINT_MARKER, 130)?;
    if bytes.len() > 129 || bytes.last() != Some(&b'\n') {
        return Err("Admin endpoint marker is invalid".to_string());
    }
    let mut socket_name = bytes;
    socket_name.pop();
    let socket_name = String::from_utf8(socket_name).map_err(|error| error.to_string())?;
    if !is_portable_socket_name(&socket_name) {
        return Err("Admin socket_name must be a 1-64 byte portable filename".to_string());
    }
    Ok(AuthenticatedAdminEndpoint {
        socket_path: parent.join(socket_name),
        parent_device: parent_metadata.dev(),
        parent_inode: parent_metadata.ino(),
        parent_directory: directory,
    })
}

pub fn read_authenticated_admin_marker(
    directory: &std::fs::File,
    name: &str,
    limit: usize,
) -> Result<Vec<u8>, String> {
    let marker = rustix::fs::openat(
        directory.as_fd(),
        name,
        rustix::fs::OFlags::RDONLY
            | rustix::fs::OFlags::NOFOLLOW
            | rustix::fs::OFlags::NONBLOCK
            | rustix::fs::OFlags::CLOEXEC,
        rustix::fs::Mode::empty(),
    )
    .map_err(|error| error.to_string())?;
    let marker = std::fs::File::from(marker);
    let metadata = marker.metadata().map_err(|error| error.to_string())?;
    if !metadata.file_type().is_file()
        || metadata.uid() != super::effective_uid::effective_uid()
        || metadata.permissions().mode() & 0o7777 != 0o600
        || metadata.nlink() != 1
    {
        return Err("Admin marker must be owner-only".to_string());
    }
    let mut bytes = Vec::new();
    marker
        .take(limit as u64)
        .read_to_end(&mut bytes)
        .map_err(|error| error.to_string())?;
    Ok(bytes)
}

/// One request to the authenticated Admin endpoint. Refused when the endpoint's socket path or
/// its parent directory's identity changed while the request was in flight.
pub async fn request_authenticated_admin(request: AdminRequest) -> Result<AdminResponse, String> {
    request_authenticated_admin_in(&default_admin_dir()?, request).await
}

/// [`request_authenticated_admin_in`] for a synchronous caller (a CLI verb such as
/// `vulpine-glyphctl attention`), on its own one-thread runtime.
pub fn request_authenticated_admin_blocking_in(
    parent: &Path,
    request: AdminRequest,
) -> Result<AdminResponse, String> {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|error| format!("no runtime for the Admin request: {error}"))?
        .block_on(request_authenticated_admin_in(parent, request))
}

/// The default Admin directory (`<state>/admin`, the gateway's own socket or the Admin relay's).
pub fn admin_dir() -> Result<PathBuf, String> {
    default_admin_dir()
}

fn verify_socket_entry(parent_directory: &std::fs::File, socket_path: &Path) -> Result<(), String> {
    let leaf = socket_path
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(|| "Admin socket path has no filename".to_string())?;
    let stat = rustix::fs::statat(
        parent_directory.as_fd(),
        leaf,
        rustix::fs::AtFlags::SYMLINK_NOFOLLOW,
    )
    .map_err(|error| format!("Admin socket unavailable: {error}"))?;
    let kind = rustix::fs::FileType::from_raw_mode(stat.st_mode);
    if kind != rustix::fs::FileType::Socket || stat.st_uid != super::effective_uid::effective_uid()
    {
        return Err("Admin socket must be an owner-only Unix socket".to_string());
    }
    Ok(())
}

/// [`request_authenticated_admin`] against the Admin directory `parent`. Public for `vulpine pack`,
/// which takes `--admin-dir` and tests against a fake gateway's folder.
pub async fn request_authenticated_admin_in(
    parent: &Path,
    request: AdminRequest,
) -> Result<AdminResponse, String> {
    let before = authenticated_admin_endpoint_in(parent)?;
    verify_socket_entry(&before.parent_directory, &before.socket_path)?;
    // One unreadable row costs that row; the rows left out are kept per read
    // for `get_admin_unreadable` (a reply that decoded whole clears its read's notes).
    let kind = super::unreadable::request_kind(&request);
    let (response, unreadable) = request_admin_tolerant(&before.socket_path, request)
        .await
        .map_err(|error| format!("Admin endpoint unavailable: {error:#}"))?;
    let after = authenticated_admin_endpoint_in(parent)?;
    if before.socket_path != after.socket_path
        || before.parent_device != after.parent_device
        || before.parent_inode != after.parent_inode
    {
        return Err("Admin endpoint authority changed during request".to_string());
    }
    super::unreadable::record(&kind, unreadable);
    Ok(response)
}

/// The bytes of one frame file the gateway named. Opened through the authenticated
/// socket directory (never a path from a client): `frames/` must be the owner's 0700 directory
/// and the file the owner's 0600 regular JPEG with one link, at most `MAX_FRAME_BYTES`.
pub fn read_admin_camera_frame(file: &str) -> Result<Vec<u8>, String> {
    let endpoint = authenticated_admin_endpoint()?;
    read_frame_from(&endpoint.parent_directory, file)
}

pub fn read_frame_from(admin_dir: &std::fs::File, file: &str) -> Result<Vec<u8>, String> {
    if !frame_file_is_safe(file) {
        return Err("frame file name is not a bare JPEG name".to_string());
    }
    let frames = rustix::fs::openat(
        admin_dir.as_fd(),
        FRAMES_DIR,
        rustix::fs::OFlags::RDONLY
            | rustix::fs::OFlags::DIRECTORY
            | rustix::fs::OFlags::NOFOLLOW
            | rustix::fs::OFlags::CLOEXEC,
        rustix::fs::Mode::empty(),
    )
    .map_err(|error| format!("frames directory: {error}"))?;
    let frames = std::fs::File::from(frames);
    let frames_metadata = frames.metadata().map_err(|error| error.to_string())?;
    if !frames_metadata.file_type().is_dir()
        || frames_metadata.uid() != super::effective_uid::effective_uid()
        || frames_metadata.permissions().mode() & 0o7777 != 0o700
    {
        return Err("frames directory must be an owner-only directory".to_string());
    }
    let frame = rustix::fs::openat(
        frames.as_fd(),
        file,
        rustix::fs::OFlags::RDONLY
            | rustix::fs::OFlags::NOFOLLOW
            | rustix::fs::OFlags::NONBLOCK
            | rustix::fs::OFlags::CLOEXEC,
        rustix::fs::Mode::empty(),
    )
    .map_err(|error| format!("frame file: {error}"))?;
    let frame = std::fs::File::from(frame);
    let metadata = frame.metadata().map_err(|error| error.to_string())?;
    if !metadata.file_type().is_file()
        || metadata.uid() != super::effective_uid::effective_uid()
        || metadata.permissions().mode() & 0o7777 != 0o600
        || metadata.nlink() != 1
        || metadata.len() > MAX_FRAME_BYTES
    {
        return Err("frame file must be an owner-only regular JPEG".to_string());
    }
    let mut bytes = Vec::with_capacity((metadata.len() as usize).min(65_536));
    frame
        .take(MAX_FRAME_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|error| error.to_string())?;
    if bytes.len() as u64 > MAX_FRAME_BYTES {
        return Err("frame file exceeds maximum size".to_string());
    }
    if !bytes.starts_with(&[0xff, 0xd8]) {
        return Err("frame file is not a JPEG".to_string());
    }
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use std::fs;

    /// The frame reader opens only bare JPEG names inside the
    /// owner-only `frames/` beside the socket, never a path, a symlink, a
    /// group-readable file or a non-JPEG.
    #[test]
    fn frame_reader_admits_only_owner_only_jpegs_by_bare_name() {
        use std::os::unix::fs::PermissionsExt as _;
        let scratch = tempfile::tempdir().unwrap();
        let root = scratch.path().to_path_buf();
        fs::create_dir_all(root.join("frames")).unwrap();
        fs::set_permissions(&root, fs::Permissions::from_mode(0o700)).unwrap();
        fs::set_permissions(root.join("frames"), fs::Permissions::from_mode(0o700)).unwrap();
        let good = root.join("frames").join("camera-1.jpg");
        fs::write(&good, [0xff, 0xd8, 0xff, 0xe0]).unwrap();
        fs::set_permissions(&good, fs::Permissions::from_mode(0o600)).unwrap();
        let loose = root.join("frames").join("camera-2.jpg");
        fs::write(&loose, [0xff, 0xd8]).unwrap();
        fs::set_permissions(&loose, fs::Permissions::from_mode(0o644)).unwrap();
        let not_jpeg = root.join("frames").join("camera-3.jpg");
        fs::write(&not_jpeg, b"hello").unwrap();
        fs::set_permissions(&not_jpeg, fs::Permissions::from_mode(0o600)).unwrap();
        std::os::unix::fs::symlink(&good, root.join("frames").join("link.jpg")).unwrap();
        let admin_dir = fs::File::open(&root).unwrap();

        assert_eq!(
            super::read_frame_from(&admin_dir, "camera-1.jpg").unwrap(),
            vec![0xff, 0xd8, 0xff, 0xe0]
        );
        assert!(super::read_frame_from(&admin_dir, "../camera-1.jpg").is_err());
        assert!(super::read_frame_from(&admin_dir, "frames/camera-1.jpg").is_err());
        assert!(
            super::read_frame_from(&admin_dir, "camera-2.jpg").is_err(),
            "0644"
        );
        assert!(
            super::read_frame_from(&admin_dir, "camera-3.jpg").is_err(),
            "not a JPEG"
        );
        assert!(
            super::read_frame_from(&admin_dir, "link.jpg").is_err(),
            "symlink"
        );
        assert!(super::read_frame_from(&admin_dir, "missing.jpg").is_err());

        fs::set_permissions(root.join("frames"), fs::Permissions::from_mode(0o755)).unwrap();
        assert!(
            super::read_frame_from(&admin_dir, "camera-1.jpg").is_err(),
            "a shared frames dir is refused"
        );
    }
}
