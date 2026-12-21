//! Two-sided version floors in the hello. Each side names the oldest version of the other it
//! works with: the gateway's `hello` carries its `gateway_version` and `min_client` (the floor per client product),
//! and the frontend's `capabilities.client_version` carries its product, its version, its `min_gateway` and how it
//! is updated. A side below the other's floor is answered `update_needed` (which side, its version, the floor, where
//! to update) instead of a refusal the operator cannot read. Additive within protocol 5: an absent field is no floor,
//! and a version that does not parse is no floor either, so an unreadable version never locks anyone out.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// The `product` the gateway side of an `update_needed` names.
pub const GATEWAY_PRODUCT: &str = "gateway";
/// A product key or a version string past this is not read (no floor).
const FIELD_MAX_CHARS: usize = 32;

/// How a frontend (or the gateway) is updated: the words a card turns into "where to update". Closed; a newer
/// word this reader does not know reads as `other`.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum UpdateRoute {
    /// The Mac apps' in-app updater (Vulpine.app's Check for Updates).
    Sparkle,
    /// The phone's TestFlight build.
    Testflight,
    /// Vulpine Gateway.app on the gateway's Mac.
    GatewayApp,
    /// The frontend did not say, or said a word this reader does not know.
    #[default]
    #[serde(other)]
    Other,
}

/// Which side of the connection is below the other's floor.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum UpdateSide {
    /// The frontend is older than the gateway admits.
    Client,
    /// The gateway is older than the frontend needs.
    Gateway,
}

/// What a frontend says of its own version in its hello (`capabilities.client_version`).
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct ClientVersion {
    /// The product key the gateway's `min_client` is keyed by (`glyph`, `phone`, ...).
    pub product: String,
    /// This build's version, `major.minor.patch`.
    pub version: String,
    /// The oldest gateway this build works with. Absent = any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub min_gateway: Option<String>,
    /// How this frontend is updated, echoed in an `update_needed` that names it.
    #[serde(default)]
    pub update_via: UpdateRoute,
}

/// The `update_needed` server event's body (`ServerEvent::UpdateNeeded`). Sent instead of
/// `capabilities_accepted`; the connection stays open and unadmitted, and the frontend should not redial it.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct UpdateNeeded {
    /// The side that is below the other's floor.
    pub side: UpdateSide,
    /// The product that needs the update: the frontend's own key, or `gateway`.
    pub product: String,
    /// The version that side runs, as `major.minor.patch`.
    pub version: String,
    /// The oldest version the other side accepts, as `major.minor.patch`.
    pub floor: String,
    /// Where to update it.
    pub update_via: UpdateRoute,
}

/// `major[.minor[.patch]]`, a leading `v` and any `-pre` or `+build` tail ignored. `None` for anything else.
pub fn parse_version(text: &str) -> Option<(u64, u64, u64)> {
    let text = text.trim();
    if text.is_empty() || text.chars().count() > FIELD_MAX_CHARS {
        return None;
    }
    let core = text.strip_prefix('v').unwrap_or(text);
    let core = core.split(['-', '+']).next()?;
    let mut parts = core.split('.');
    let mut next = |required: bool| match parts.next() {
        Some(part) if !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit()) => {
            part.parse().ok()
        }
        None if !required => Some(0),
        _ => None,
    };
    let version = (next(true)?, next(false)?, next(false)?);
    parts.next().is_none().then_some(version)
}

fn written((major, minor, patch): (u64, u64, u64)) -> String {
    format!("{major}.{minor}.{patch}")
}

/// Both parse and `version` is older than `floor`: the canonical pair. Anything unreadable is no floor.
fn below(version: &str, floor: &str) -> Option<(String, String)> {
    let (version, floor) = (parse_version(version)?, parse_version(floor)?);
    (version < floor).then(|| (written(version), written(floor)))
}

/// The gateway's verdict on a frontend's hello: the frontend below the gateway's floor for its product first,
/// then the gateway below the frontend's `min_gateway`. `None` admits (no version, no floor, or both met).
pub fn floor_verdict(
    gateway_version: &str,
    min_client: &BTreeMap<String, String>,
    client: Option<&ClientVersion>,
) -> Option<UpdateNeeded> {
    let client = client?;
    let product = client.product.trim();
    if let Some((version, floor)) = min_client
        .get(product)
        .and_then(|floor| below(&client.version, floor))
    {
        return Some(UpdateNeeded {
            side: UpdateSide::Client,
            product: product.to_string(),
            version,
            floor,
            update_via: client.update_via,
        });
    }
    let (version, floor) = below(gateway_version, client.min_gateway.as_deref()?)?;
    Some(UpdateNeeded {
        side: UpdateSide::Gateway,
        product: GATEWAY_PRODUCT.to_string(),
        version,
        floor,
        update_via: UpdateRoute::GatewayApp,
    })
}

#[cfg(test)]
#[path = "version_floor_tests.rs"]
mod tests;
