//! Where the Admin socket lives: `<state>/admin/<socket_name>` under the vulpine state root
//! (`roots`), the name a 1-64 byte portable file name.

use std::path::PathBuf;

/// The socket's file name when `[admin] socket_name` is not set.
pub const DEFAULT_ADMIN_SOCKET_NAME: &str = "admin.sock";
/// The directory under the state root that holds the socket, the markers and `frames/`.
pub const ADMIN_DIR: &str = "admin";

/// 1-64 bytes of `[A-Za-z0-9._-]`, never `.` or `..`.
pub fn is_portable_socket_name(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 64
        && value != "."
        && value != ".."
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.'))
}

/// `<state>/admin/<socket_name>`, or the refusal when the name is not portable.
pub fn admin_socket_path(socket_name: &str) -> Result<PathBuf, &'static str> {
    if !is_portable_socket_name(socket_name) {
        return Err("Admin socket_name must be a 1-64 byte portable filename");
    }
    Ok(crate::roots::state_dir().join(ADMIN_DIR).join(socket_name))
}

/// The default socket's path (`<state>/admin/admin.sock`).
pub fn default_admin_socket_path() -> PathBuf {
    crate::roots::state_dir()
        .join(ADMIN_DIR)
        .join(DEFAULT_ADMIN_SOCKET_NAME)
}
