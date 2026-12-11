//! Beta program routes (`/api/beta/*`) — status, waitlist, (de)reactivation.

use axum::extract::State;
use axum::extension::Extension;
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Value};
use sqlx;

use pen_core::db::users as db;
use pen_core::error::ApiError;
use pen_core::models::AuthUser;

use crate::state::AppState;

/// GET /api/beta/status — optional auth (public read of the beta flag).
pub async fn status(State(state): State<AppState>) -> Json<Value> {
    Json(json!({ "betaEnabled": true }))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WaitlistBody {
    pub email: String,
    pub name: Option<String>,
}

/// POST /api/beta/waitlist — idempotent join.
pub async fn join_waitlist(
    State(state): State<AppState>,
    Json(body): Json<WaitlistBody>,
) -> Result<Json<Value>, ApiError> {
    let email = body.email.trim().to_lowercase();
    if !email.contains('@') || email.len() > 255 {
        return Err(ApiError::bad_request("INVALID_EMAIL", "Email invalide"));
    }
    sqlx_ok(
        &state,
        "INSERT INTO beta_waitlist (id, email, name, joined_at) VALUES (gen_random_uuid(), $1, $2, now()) ON CONFLICT (email) DO NOTHING",
        vec![email.clone(), body.name.unwrap_or_default()],
    )
    .await?;
    Ok(Json(json!({ "success": true })))
}

pub async fn reactivate(
    State(state): State<AppState>,
    Extension(user): Extension<AuthUser>,
) -> Result<Json<Value>, ApiError> {
    sqlx_ok(
        &state,
        "UPDATE users SET beta_status = 'active', beta_joined_at = COALESCE(beta_joined_at, now()), updated_at = now() WHERE id = $1",
        vec![user.id.clone()],
    )
    .await?;
    Ok(Json(json!({ "success": true, "betaStatus": "active" })))
}

pub async fn deactivate(
    State(state): State<AppState>,
    Extension(user): Extension<AuthUser>,
) -> Result<Json<Value>, ApiError> {
    sqlx_ok(
        &state,
        "UPDATE users SET beta_status = 'inactive', beta_deactivated_at = now(), beta_reactivation_deadline = now() + interval '30 days', updated_at = now() WHERE id = $1",
        vec![user.id.clone()],
    )
    .await?;
    Ok(Json(json!({ "success": true, "betaStatus": "inactive" })))
}

/// Tiny helper for single-string-parameter statements (keeps this file tidy).
async fn sqlx_ok(state: &AppState, sql: &str, params: Vec<String>) -> Result<(), ApiError> {
    let mut q = sqlx::query(sql);
    for p in params {
        q = q.bind(p);
    }
    q.execute(&state.db().main).await.map_err(ApiError::internal)?;
    Ok(())
}
