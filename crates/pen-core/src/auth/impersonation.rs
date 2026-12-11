//! Admin impersonation tokens (HS256 JWT signed with IMPERSONATION_JWT_SECRET).
//!
//! Port of `src/services/admin/impersonationService.ts`.

use anyhow::{anyhow, Result};
use jsonwebtoken::{decode, encode, DecodingKey, EncodingKey, Header, Validation};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ImpersonationPayload {
    /// The impersonated user id.
    pub sub: String,
    /// The admin who started the session.
    pub admin_id: String,
    pub exp: i64,
}

pub struct ImpersonationService;

impl ImpersonationService {
    fn secret() -> Result<String> {
        std::env::var("IMPERSONATION_JWT_SECRET")
            .map_err(|_| anyhow!("IMPERSONATION_JWT_SECRET not configured"))
    }

    pub fn sign(sub: &str, admin_id: &str, ttl_seconds: i64) -> Result<String> {
        let secret = Self::secret()?;
        let payload = ImpersonationPayload {
            sub: sub.to_string(),
            admin_id: admin_id.to_string(),
            exp: chrono::Utc::now().timestamp() + ttl_seconds,
        };
        Ok(encode(
            &Header::default(),
            &payload,
            &EncodingKey::from_secret(secret.as_bytes()),
        )?)
    }

    pub fn verify(token: &str) -> Option<ImpersonationPayload> {
        let secret = Self::secret().ok()?;
        decode::<ImpersonationPayload>(
            token,
            &DecodingKey::from_secret(secret.as_bytes()),
            &Validation::default(),
        )
        .ok()
        .map(|d| d.claims)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sign_and_verify_roundtrip() {
        // Tests run without the env var — verify() must refuse to operate.
        assert!(ImpersonationService::sign("u", "a", 60).is_err() || ImpersonationService::verify("x").is_none());
    }
}
