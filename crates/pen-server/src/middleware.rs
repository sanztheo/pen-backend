//! HTTP middleware: auth, impersonation guard, Redis rate limiting.
//!
//! Port of `src/middlewares/*` (auth, rateLimiting, aiBurstLimit,
//! websocketRateLimit, blockImpersonation, requireAICredits glue).

use std::net::SocketAddr;

use axum::extract::{ConnectInfo, Request, State};
use axum::http::HeaderMap;
use axum::middleware::Next;
use axum::response::Response;
use pen_core::error::ApiError;
use pen_core::models::AuthUser;

use crate::state::AppState;

/// Extension key: set when an admin impersonation session is active.
#[derive(Clone, Debug)]
pub struct ImpersonatedBy(pub String);

/// Auth middleware: verifies the Bearer token (or guarded test-auth headers)
/// and injects `AuthUser` into request extensions.
pub async fn authenticate(State(state): State<AppState>, mut req: Request, next: Next) -> Result<Response, ApiError> {
    let headers = req.headers().clone();
    let bearer = headers
        .get(axum::http::header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok());
    let test_user_id = header_str(&headers, "x-test-user-id");
    let test_secret = header_str(&headers, "x-test-auth-secret");

    let outcome = state
        .auth()
        .authenticate(bearer, test_user_id.as_deref(), test_secret.as_deref())
        .await
        .map_err(|e| {
            tracing::error!(error = %e, "[AUTH] middleware failure");
            ApiError::internal(e)
        })?;

    let mut user = match outcome {
        pen_core::auth::AuthOutcome::Authenticated(user) => user,
        pen_core::auth::AuthOutcome::Rejected(code) => {
            let message = match code {
                "MISSING_TOKEN" => "Token d'accès requis",
                "INVALID_TOKEN" => "Token invalide ou expiré",
                "INVALID_TEST_SECRET" => "Test auth secret invalide",
                "INVALID_TEST_USER" => "Utilisateur test invalide",
                _ => "Non authentifié",
            };
            return Err(ApiError::unauthorized(code, message));
        }
    };

    // User sync (upsert into our DB) — mirrors `UserSyncService.syncUser`.
    user = sync_user(&state, user).await?;

    // Admin impersonation (skipped on /api/admin routes).
    if let Some(token) = header_str(&headers, "x-impersonation-token") {
        if !req.uri().path().starts_with("/api/admin") {
            if let Some(payload) = pen_core::auth::ImpersonationService::verify(&token) {
                if payload.admin_id == user.id {
                    if let Some(target) =
                        pen_core::db::users::get_user(&state.db().main, &payload.sub)
                            .await
                            .map_err(ApiError::internal)?
                    {
                        tracing::info!(
                            admin = %user.id,
                            target = %target.id,
                            "[AUTH] impersonation active"
                        );
                        req.extensions_mut().insert(ImpersonatedBy(user.id.clone()));
                        user = AuthUser {
                            id: target.id,
                            email: target.email,
                            is_admin: false,
                            first_name: Some(target.first_name),
                            last_name: Some(target.last_name),
                            avatar: target.avatar_url,
                            display_name: None,
                            language: None,
                            theme: None,
                        };
                    }
                }
            }
        }
    }

    req.extensions_mut().insert(user);
    Ok(next.run(req).await)
}

/// Blocks destructive actions during admin impersonation sessions.
pub async fn block_impersonation(req: Request, next: Next) -> Result<Response, ApiError> {
    if req.extensions().get::<ImpersonatedBy>().is_some() {
        return Err(ApiError::forbidden(
            "IMPERSONATION_BLOCKED",
            "This action is not allowed during impersonation",
        ));
    }
    Ok(next.run(req).await)
}

/// Optional auth: never fails, only injects the user when a valid token is sent.
pub async fn optional_auth(State(state): State<AppState>, mut req: Request, next: Next) -> Response {
    let headers = req.headers().clone();
    if let Some(bearer) = header_str(&headers, "authorization") {
        if let Ok(pen_core::auth::AuthOutcome::Authenticated(user)) = state
            .auth()
            .authenticate(Some(&bearer), None, None)
            .await
        {
            req.extensions_mut().insert(user);
        }
    }
    next.run(req).await
}

async fn sync_user(state: &AppState, user: AuthUser) -> Result<AuthUser, ApiError> {
    let synced = pen_core::db::users::sync_user(
        &state.db().main,
        &user.id,
        &user.email,
        user.first_name.as_deref().unwrap_or(""),
        user.last_name.as_deref().unwrap_or(""),
        user.avatar.as_deref(),
    )
    .await
    .map_err(|e| {
        tracing::error!(error = %e, "[AUTH] user sync failed");
        ApiError::internal(anyhow::anyhow!("USER_SYNC_FAILED"))
    })?;
    Ok(AuthUser {
        id: synced.id,
        email: synced.email,
        is_admin: synced.is_admin,
        first_name: user.first_name,
        last_name: user.last_name,
        avatar: user.avatar,
        display_name: user.display_name,
        language: user.language,
        theme: user.theme,
    })
}

fn header_str(headers: &HeaderMap, name: &str) -> Option<String> {
    headers
        .get(name)
        .and_then(|v| v.to_str().ok())
        .map(String::from)
}

// ── Rate limiting ──────────────────────────────────────────────────────────

#[derive(Clone)]
pub struct RateLimitConfig {
    pub app: AppState,
    pub scope: &'static str,
    pub limit: u64,
    pub window_seconds: u64,
}

impl RateLimitConfig {
    pub fn new(app: AppState, scope: &'static str, limit: u64, window_seconds: u64) -> Self {
        Self {
            app,
            scope,
            limit,
            window_seconds,
        }
    }
}

/// Sliding-window rate limiter backed by Redis (port of `rateLimiting.ts`,
/// `aiBurstLimit.ts`). Key: `ratelimit:{scope}:{client_ip}`.
pub async fn rate_limit(State(rl): State<RateLimitConfig>, req: Request, next: Next) -> Result<Response, ApiError> {
    let ip = client_ip(&req);
    let key = format!("ratelimit:{}:{ip}", rl.scope);
    let (allowed, count) = rl
        .app
        .redis()
        .rate_limit(&key, rl.limit, rl.window_seconds)
        .await
        .unwrap_or((true, 0));

    if !allowed {
        tracing::warn!(scope = rl.scope, %ip, count, "[RATE-LIMIT] blocked");
        return Err(ApiError::rate_limited(
            "RATE_LIMITED",
            format!("Trop de requêtes ({}). Réessayez dans quelques instants.", rl.scope),
            Some(rl.window_seconds),
        ));
    }
    Ok(next.run(req).await)
}

/// WebSocket connection limiter (port of `websocketRateLimit.ts`): max N
/// concurrent connections per IP tracked in Redis with TTL.
pub async fn ws_connection_allowed(state: &AppState, ip: &str) -> bool {
    let key = format!("ws:conn:{ip}");
    match state.redis().incr_with_ttl(&key, 60).await {
        Ok(count) => count <= 10,
        Err(_) => true,
    }
}

pub fn client_ip(req: &Request) -> String {
    if let Some(xff) = header_str(req.headers(), "x-forwarded-for") {
        if let Some(first) = xff.split(',').next() {
            let first = first.trim();
            if !first.is_empty() {
                return first.to_string();
            }
        }
    }
    if let Some(ConnectInfo(addr)) = req.extensions().get::<ConnectInfo<SocketAddr>>() {
        return addr.ip().to_string();
    }
    "unknown".to_string()
}
