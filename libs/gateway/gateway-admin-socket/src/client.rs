//! The Admin socket's client transport:
//! one newline-terminated JSON request, the write half shut, the response read to EOF under
//! `MAX_ADMIN_RESPONSE_BYTES` and `ADMIN_IO_TIMEOUT`, decoded into the typed `AdminResponse`, then
//! handed to a validator. `request_admin` passes `bounds::validate_admin_response` (every value
//! bound the gateway enforces);
//! `request_admin_decoded_only` passes a no-op (the typed decode and the byte bound only).
//! `request_admin_tolerant` reads a reply row by row when it does not decode
//! whole (`crate::tolerant`) and returns a note for every row it left out, so one unreadable row
//! costs that row in an Admin card, not the tab.

use std::path::Path;

// The owner-socket client: the checks a caller makes before it trusts the socket.
pub mod effective_uid;
pub mod endpoint;
pub mod packs;
pub mod unreadable;

use anyhow::{Context as _, Result};
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::net::UnixStream;
use tokio::time::timeout;
use vulpine_protocol::{AdminRequest, AdminResponse};

use crate::markers::{ADMIN_IO_TIMEOUT, MAX_ADMIN_RESPONSE_BYTES};
use crate::tolerant::{decode_admin_response, AdminUnreadable};

/// One request; `validate` runs on the decoded response before it is returned.
pub async fn request_admin_with<F>(
    path: &Path,
    request: AdminRequest,
    validate: F,
) -> Result<AdminResponse>
where
    F: FnOnce(&AdminResponse) -> Result<()>,
{
    timeout(
        ADMIN_IO_TIMEOUT,
        request_admin_inner(path, request, false, validate),
    )
    .await
    .context("Admin client request timed out")?
    .map(|(response, _)| response)
}

/// One request, its response bounded, decoded and checked by
/// [`crate::bounds::validate_admin_response`], every value bound the gateway enforces.
pub async fn request_admin(path: &Path, request: AdminRequest) -> Result<AdminResponse> {
    request_admin_with(path, request, crate::bounds::validate_admin_response).await
}

/// [`request_admin`], with a reply that does not decode whole read row by
/// row (`crate::tolerant::decode_admin_response`): the response without the rows it could not
/// read, and a note naming each. Every value bound is still checked on what is returned.
pub async fn request_admin_tolerant(
    path: &Path,
    request: AdminRequest,
) -> Result<(AdminResponse, Vec<AdminUnreadable>)> {
    timeout(
        ADMIN_IO_TIMEOUT,
        request_admin_inner(path, request, true, crate::bounds::validate_admin_response),
    )
    .await
    .context("Admin client request timed out")?
}

/// One request with the typed decode and the byte bound only (no value bound checked).
pub async fn request_admin_decoded_only(
    path: &Path,
    request: AdminRequest,
) -> Result<AdminResponse> {
    request_admin_with(path, request, |_| Ok(())).await
}

async fn request_admin_inner<F>(
    path: &Path,
    request: AdminRequest,
    row_by_row: bool,
    validate: F,
) -> Result<(AdminResponse, Vec<AdminUnreadable>)>
where
    F: FnOnce(&AdminResponse) -> Result<()>,
{
    let mut stream = UnixStream::connect(path).await.with_context(|| {
        // The sentence reaches a terminal and a pasted report, so the login in the path is masked.
        let path = crate::log_scrub::scrub_log_line(&path.display().to_string());
        format!("connect Admin socket {path}")
    })?;
    let mut encoded = serde_json::to_vec(&request).context("encode Admin request")?;
    encoded.push(b'\n');
    stream
        .write_all(&encoded)
        .await
        .context("write Admin request")?;
    stream.shutdown().await.context("finish Admin request")?;
    let mut response = Vec::new();
    stream
        .take(MAX_ADMIN_RESPONSE_BYTES + 1)
        .read_to_end(&mut response)
        .await
        .context("read Admin response")?;
    if response.len() as u64 > MAX_ADMIN_RESPONSE_BYTES {
        anyhow::bail!("Admin response exceeds byte bound");
    }
    let (response, unreadable) = if row_by_row {
        decode_admin_response(&response).context("decode Admin response")?
    } else {
        let response: AdminResponse =
            serde_json::from_slice(&response).context("decode Admin response")?;
        (response, Vec::new())
    };
    validate(&response).context("validate Admin response")?;
    Ok((response, unreadable))
}
