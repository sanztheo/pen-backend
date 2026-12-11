//! Clerk authentication — JWT session verification via JWKS.
//!
//! Port of `src/services/auth.ts` + `src/middlewares/auth.ts` (without the
//! Express glue). Verifies Clerk session tokens the way `@clerk/backend`
//! does: pick the JWKS from the token issuer, validate `exp`/`nbf`/signature,
//! then hydrate/sync the user row from the Clerk Backend API.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::{anyhow, Result};
use base64::Engine;
use jsonwebtoken::jwk::JwkSet;
use jsonwebtoken::{decode, decode_header, Algorithm, DecodingKey, Validation};
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use tokio::sync::RwLock;

use crate::models::AuthUser;

const JWKS_CACHE_TTL: Duration = Duration::from_secs(60 * 60);
const ALLOWED_ISSUER_SUFFIXES: [&str; 2] = [".clerk.accounts.dev", ".clerk.com"];

/// Decode JWT claims WITHOUT signature verification (to read `iss`/`kid`
/// before picking the right JWKS). The real verification follows.
fn decode_claims_unverified<T: DeserializeOwned>(token: &str) -> Result<T> {
    let mut parts = token.split('.');
    let _header = parts.next().ok_or_else(|| anyhow!("malformed jwt"))?;
    let payload = parts.next().ok_or_else(|| anyhow!("malformed jwt"))?;
    let decoded = base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(payload)?;
    Ok(serde_json::from_slice(&decoded)?)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct SessionClaims {
    sub: String,
    #[serde(default)]
    exp: Option<i64>,
    #[serde(default)]
    nbf: Option<i64>,
    #[serde(default)]
    iss: String,
    #[serde(default)]
    azp: Option<String>,
}

#[derive(Clone)]
struct CachedJwks {
    keys: Arc<JwkSet>,
    fetched_at: Instant,
}

#[derive(Clone)]
pub struct ClerkAuth {
    secret_key: String,
    /// Optional strict issuer allowlist (CLERK_ISSUER).
    issuer: Option<String>,
    http: reqwest::Client,
    jwks_cache: Arc<RwLock<HashMap<String, CachedJwks>>>,
}

impl ClerkAuth {
    pub fn new(secret_key: String, issuer: Option<String>) -> Self {
        Self {
            secret_key,
            issuer,
            http: reqwest::Client::new(),
            jwks_cache: Arc::new(RwLock::new(HashMap::new())),
        }
    }

    /// Verify a Clerk session token and return the principal (`sub`, email…).
    pub async fn verify_token(&self, token: &str) -> Result<AuthUser> {
        let header = decode_header(token)?;
        let kid = header.kid.ok_or_else(|| anyhow!("token missing kid"))?;
        let claims_partial: SessionClaims = decode_claims_unverified(token)?;

        let issuer = claims_partial.iss.clone();
        if issuer.is_empty() {
            return Err(anyhow!("token missing iss"));
        }
        if let Some(expected) = &self.issuer {
            if &issuer != expected {
                return Err(anyhow!("token issuer mismatch: {issuer}"));
            }
        } else if !ALLOWED_ISSUER_SUFFIXES.iter().any(|s| issuer.ends_with(s)) {
            return Err(anyhow!("token issuer not a Clerk domain: {issuer}"));
        }

        let jwks = self.jwks_for(&issuer).await?;
        let jwk = jwks
            .keys
            .iter()
            .find(|k| {
                k.common
                    .key_id
                    .as_deref()
                    .map(|id| id == kid)
                    .unwrap_or(false)
            })
            .ok_or_else(|| anyhow!("no matching JWK for kid {kid}"))?;

        let decoding_key = DecodingKey::from_jwk(jwk)?;
        let mut validation = Validation::new(Algorithm::RS256);
        validation.set_issuer(&[&issuer]);
        validation.validate_exp = true;
        validation.validate_nbf = false; // checked manually below

        let data = decode::<SessionClaims>(token, &decoding_key, &validation)?;
        let claims = data.claims;

        if let Some(nbf) = claims.nbf {
            let now = chrono::Utc::now().timestamp();
            if nbf > now {
                return Err(anyhow!("token not yet valid"));
            }
        }

        let clerk_user = self.fetch_clerk_user(&claims.sub).await?;
        Ok(clerk_user)
    }

    /// Fetch the user profile from the Clerk Backend API.
    pub async fn fetch_clerk_user(&self, user_id: &str) -> Result<AuthUser> {
        let url = format!("https://api.clerk.com/v1/users/{user_id}");
        let resp = self
            .http
            .get(&url)
            .bearer_auth(&self.secret_key)
            .timeout(crate::utils::CLERK_TIMEOUT)
            .send()
            .await?
            .error_for_status()?;
        let body: serde_json::Value = resp.json().await?;

        let email = body["email_addresses"][0]["email_address"]
            .as_str()
            .unwrap_or("")
            .to_string();
        let first_name = body["first_name"].as_str().unwrap_or("").to_string();
        let last_name = body["last_name"].as_str().unwrap_or("").to_string();
        let image_url = body["image_url"].as_str().map(String::from);
        let public_meta = &body["public_metadata"];

        Ok(AuthUser {
            id: user_id.to_string(),
            email,
            is_admin: false,
            first_name: Some(first_name.clone()),
            last_name: Some(last_name.clone()),
            avatar: image_url,
            display_name: Some(format!("{first_name} {last_name}").trim().to_string()),
            language: public_meta["language"].as_str().map(String::from),
            theme: public_meta["theme"].as_str().map(String::from),
        })
    }

    async fn jwks_for(&self, issuer: &str) -> Result<Arc<JwkSet>> {
        {
            let cache = self.jwks_cache.read().await;
            if let Some(entry) = cache.get(issuer) {
                if entry.fetched_at.elapsed() < JWKS_CACHE_TTL {
                    return Ok(entry.keys.clone());
                }
            }
        }

        let url = format!("{issuer}/.well-known/jwks.json");
        let keys: JwkSet = self
            .http
            .get(&url)
            .timeout(crate::utils::CLERK_TIMEOUT)
            .send()
            .await?
            .error_for_status()?
            .json()
            .await?;
        let keys = Arc::new(keys);

        let mut cache = self.jwks_cache.write().await;
        cache.insert(
            issuer.to_string(),
            CachedJwks {
                keys: keys.clone(),
                fetched_at: Instant::now(),
            },
        );
        Ok(keys)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn issuer_allowlist_matches_clerk_domains() {
        assert!(ALLOWED_ISSUER_SUFFIXES
            .iter()
            .any(|s| "https://foo.clerk.accounts.dev".ends_with(s)));
        assert!(!ALLOWED_ISSUER_SUFFIXES
            .iter()
            .any(|s| "https://evil.example.com".ends_with(s)));
    }
}
