//! Local correlation between two native processes, not a new protocol event.
use crate::{validate_render, CardSpec, RenderComponentKind, RenderData, ReplyTiming};
use sha2::{Digest, Sha256};

impl ReplyTiming {
    /// Match the exact recorded intervals and comparison, not the possibly
    /// unchanged conclusion or the ID shared by both turns. The digest is
    /// neither a credential nor a receipt. Keep it off logs and the network.
    pub fn paint_key(turn: &str, id: &str, card: &CardSpec) -> Option<[u8; 32]> {
        if turn.trim().is_empty() {
            return None;
        }
        let (timing, previous) = Self::recognize(card)?;
        validate_render(
            id,
            RenderComponentKind::Card,
            &RenderData::Card(card.clone()),
            None,
        )
        .ok()?;
        let encoded = serde_json::to_vec(&(turn, id, timing.spans(), previous)).ok()?;
        Some(Sha256::digest(encoded).into())
    }
}
