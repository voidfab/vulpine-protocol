//! Isolated startup check for a decision hardpoint. No turn, breaker or operator text is involved.

use std::{fmt, net::SocketAddr, time::Duration};

use serde_json::{json, Value};

use crate::{check_reply, http, Endpoint, ModelIdentity, Severity};

/// Stable, non-sensitive failure details for the gateway bind receipt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QualificationError {
    NotLoopback,
    TimedOut,
    NotReady,
    WrongModel,
    InvalidAnswer,
}

impl fmt::Display for QualificationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::NotLoopback => "decision endpoint must be on loopback",
            Self::TimedOut => "decision qualification timed out",
            Self::NotReady => "decision endpoint is not ready",
            Self::WrongModel => "decision endpoint did not serve the declared model",
            Self::InvalidAnswer => "decision endpoint failed the typed choice check",
        })
    }
}

impl std::error::Error for QualificationError {}

/// Check identity and one synthetic choice at the same address under one caller-supplied deadline.
/// This tests wire compatibility, not routing quality.
///
/// # Errors
/// Refuses non-local endpoints, missing or mismatched identities, HTTP errors, timeouts,
/// and replies that cannot be routed on under `decision.v1`.
#[allow(
    clippy::map_err_ignore,
    reason = "QualificationError is a closed set of stable, non-sensitive words for the bind receipt: the cause \
              (an HTTP, UTF-8 or timer error) is never shown"
)]
pub async fn qualify_primary(
    address: SocketAddr,
    model: &str,
    deadline: Duration,
) -> Result<(), QualificationError> {
    use QualificationError::{InvalidAnswer, NotReady};
    if !address.ip().is_loopback() {
        return Err(QualificationError::NotLoopback);
    }
    let endpoint = Endpoint::parse(&format!("http://{address}/v1/systemone"))
        .map_err(|_| QualificationError::NotLoopback)?;
    // Both replies are tiny; the larger cap for live decision packs is not needed here.
    const LIMIT: usize = 32 * 1024;
    tokio::time::timeout(deadline, async {
        let ready = http::get(&endpoint.at("/ready"), LIMIT)
            .await
            .map_err(|_| NotReady)?;
        catalog_identity(Some(ready.status), &ready.body, model)?;
        let request = json!({
            "model": model, "state": "The sample is blue.",
            "questions": {"color": {"type": "choice", "instructions": "Pick the sample color.",
                "criteria": {"blue": "Blue", "other": "Another color"}}}
        })
        .to_string();
        let answer = http::post_json(&endpoint, request.as_bytes(), None, LIMIT)
            .await
            .map_err(|_| InvalidAnswer)?;
        if answer.status != 200 {
            return Err(InvalidAnswer);
        }
        let reply = std::str::from_utf8(&answer.body).map_err(|_| InvalidAnswer)?;
        let differences = check_reply(&request, reply, Some(model)).map_err(|_| InvalidAnswer)?;
        if differences.iter().any(|d| d.severity() == Severity::Refuse) {
            return Err(InvalidAnswer);
        }
        Ok(())
    })
    .await
    .map_err(|_| QualificationError::TimedOut)?
}

/// Startup and subsequent Catalog readiness checks must attest the same model.
#[allow(
    clippy::map_err_ignore,
    reason = "a /ready body that is not JSON is the closed word NotReady; serde's message is never shown"
)]
pub(super) fn catalog_identity(
    status: Option<u16>,
    body: &[u8],
    model: &str,
) -> Result<ModelIdentity, QualificationError> {
    use QualificationError::{NotReady, WrongModel};
    if status != Some(200) {
        return Err(NotReady);
    }
    let body: Value = serde_json::from_slice(body).map_err(|_| NotReady)?;
    if body
        .get("ready")
        .is_some_and(|ready| ready.as_bool() != Some(true))
    {
        return Err(NotReady);
    }
    ModelIdentity::from_object(&body)
        .filter(|id| id.model.as_deref() == Some(model))
        .ok_or(WrongModel)
}
