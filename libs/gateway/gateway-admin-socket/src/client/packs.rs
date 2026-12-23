//! The packs answer from the gateway's reply, held to its bounds, for `vulpine pack`.

use vulpine_protocol::{validate_admin_packs, AdminPacks, AdminResponse};

/// The packs answer from the gateway's reply, held to its bounds.
pub fn packs_from_response(response: AdminResponse) -> Result<AdminPacks, String> {
    match response {
        AdminResponse::Packs { packs } => {
            validate_admin_packs(&packs)
                .map_err(|field| format!("the packs answer is out of bounds at {field}"))?;
            Ok(*packs)
        }
        AdminResponse::Error { code, message, .. } => Err(format!("{code}: {message}")),
        _ => Err("unexpected non-packs response for a packs request".to_string()),
    }
}

#[cfg(test)]
mod tests {
    use vulpine_protocol::{AdminPacksAnswer, ADMIN_PROTOCOL_VERSION};

    use super::*;

    fn unavailable(reason: &str) -> AdminResponse {
        AdminResponse::Packs {
            packs: Box::new(AdminPacks {
                protocol_version: ADMIN_PROTOCOL_VERSION,
                observed_at_ms: 1_u64.into(),
                answer: AdminPacksAnswer::Unavailable {
                    reason: reason.into(),
                },
            }),
        }
    }

    #[test]
    fn only_a_bounded_packs_answer_is_read() {
        let packs = packs_from_response(unavailable("packs_off")).unwrap();
        assert_eq!(
            packs.answer,
            AdminPacksAnswer::Unavailable {
                reason: "packs_off".into()
            }
        );
        assert!(packs_from_response(unavailable("off for now"))
            .unwrap_err()
            .contains("out of bounds at reason"));
        let error = AdminResponse::Error {
            protocol_version: ADMIN_PROTOCOL_VERSION,
            request_id: None,
            code: "unsupported".into(),
            message: "this gateway predates packs".into(),
        };
        assert!(packs_from_response(error)
            .unwrap_err()
            .starts_with("unsupported"));
    }
}
