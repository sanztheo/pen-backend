//! AI credits routes (`/api/ai-credits/*`).

use axum::extract::State;
use axum::extension::Extension;
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Value};

use pen_core::db::credits as db;
use pen_core::error::ApiError;
use pen_core::models::AuthUser;

use crate::state::AppState;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeductBody {
    #[serde(default = "default_cost")]
    pub cost: f64,
    #[serde(default)]
    pub action: Option<String>,
}

fn default_cost() -> f64 {
    1.0
}

pub async fn deduct(
    State(state): State<AppState>,
    Extension(user): Extension<AuthUser>,
    Json(body): Json<DeductBody>,
) -> Result<Json<Value>, ApiError> {
    let outcome = db::deduct_credits(
        &state.db().main,
        &user.id,
        body.cost,
        body.action.as_deref(),
    )
    .await
    .map_err(ApiError::internal)?;
    if !outcome.success {
        return Ok(Json(json!({
            "success": false,
            "error": outcome.message,
            "code": "CREDITS_DEDUCTION_FAILED",
            "remainingCredits": outcome.remaining_credits,
            "limitReached": outcome.limit_reached,
        })));
    }
    Ok(Json(json!({
        "success": true,
        "remainingCredits": outcome.remaining_credits,
    })))
}

pub async fn remaining(
    State(state): State<AppState>,
    Extension(user): Extension<AuthUser>,
) -> Result<Json<Value>, ApiError> {
    let remaining = db::remaining_credits(&state.db().main, &user.id).await?;
    Ok(Json(json!({ "remainingCredits": remaining })))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CanUseQuery {
    #[serde(default = "default_cost")]
    pub cost: f64,
}

pub async fn can_use(
    State(state): State<AppState>,
    Extension(user): Extension<AuthUser>,
    axum::extract::Query(q): axum::extract::Query<CanUseQuery>,
) -> Result<Json<Value>, ApiError> {
    let remaining = db::remaining_credits(&state.db().main, &user.id).await?;
    let can = remaining < 0.0 || remaining >= q.cost;
    Ok(Json(json!({ "canUse": can, "remainingCredits": remaining })))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RefundBody {
    pub cost: f64,
    #[serde(default)]
    pub action: Option<String>,
    #[serde(default)]
    pub reason: Option<String>,
}

pub async fn refund(
    State(state): State<AppState>,
    Extension(user): Extension<AuthUser>,
    Json(body): Json<RefundBody>,
) -> Result<Json<Value>, ApiError> {
    let remaining = db::refund_credits(
        &state.db().main,
        &user.id,
        body.cost,
        body.action.as_deref(),
        body.reason.as_deref(),
    )
    .await
    .map_err(ApiError::internal)?;
    Ok(Json(json!({ "success": true, "remainingCredits": remaining })))
}
