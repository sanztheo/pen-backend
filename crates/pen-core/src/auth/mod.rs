//! Authentication entrypoints: Clerk JWT + guarded test auth.

pub mod clerk;
pub mod impersonation;

pub use clerk::ClerkAuth;
pub use impersonation::ImpersonationService;

use anyhow::Result;

use crate::config::{Config, TestAuthConfig};
use crate::models::AuthUser;

/// Resolve the request principal, honouring the guarded test-auth mode
/// (5 safeguards — see `src/middlewares/auth.ts`).
pub struct Authenticator {
    pub clerk: ClerkAuth,
    test_auth: Option<TestAuthConfig>,
}

pub enum AuthOutcome {
    Authenticated(AuthUser),
    /// Test-auth secret invalid / test user unloadable.
    Rejected(&'static str),
}

impl Authenticator {
    pub fn new(config: &Config) -> Self {
        Self {
            clerk: ClerkAuth::new(config.clerk_secret_key.clone(), config.clerk_issuer.clone()),
            test_auth: config.test_auth.clone(),
        }
    }

    pub async fn authenticate(
        &self,
        bearer_token: Option<&str>,
        test_user_id: Option<&str>,
        test_secret: Option<&str>,
    ) -> Result<AuthOutcome> {
        // 🛡️ Test-auth mode (development only, already vetted at boot).
        if let (Some(cfg), Some(user_id)) = (&self.test_auth, test_user_id) {
            if test_secret != Some(cfg.secret.as_str()) {
                tracing::warn!(%user_id, "[TEST-AUTH] invalid secret");
                return Ok(AuthOutcome::Rejected("INVALID_TEST_SECRET"));
            }
            tracing::warn!(%user_id, "[TEST-AUTH] mode used");
            let user = self.clerk.fetch_clerk_user(user_id).await?;
            return Ok(AuthOutcome::Authenticated(user));
        }

        let token = match bearer_token {
            Some(t) => t,
            None => return Ok(AuthOutcome::Rejected("MISSING_TOKEN")),
        };
        let token = token
            .strip_prefix("Bearer ")
            .or_else(|| token.strip_prefix("bearer "))
            .unwrap_or(token);

        match self.clerk.verify_token(token).await {
            Ok(user) => Ok(AuthOutcome::Authenticated(user)),
            Err(e) => {
                tracing::debug!(error = %e, "[AUTH] token verification failed");
                Ok(AuthOutcome::Rejected("INVALID_TOKEN"))
            }
        }
    }
}
