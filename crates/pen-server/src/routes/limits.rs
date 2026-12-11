//! Plan limits routes (`/api/limits/*`).

use axum::extract::{Path, State};
use axum::extension::Extension;
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Value};

use pen_core::error::ApiError;
use pen_core::models::{plan_limits, AuthUser};

use crate::state::AppState;

pub async fn get_limits(
    State(state): State<AppState>,
    Extension(user): Extension<AuthUser>,
) -> Result<Json<Value>, ApiError> {
    let limits = pen_core::db::users::get_or_create_limits(&state.db().main, &user.id)
        .await
        .map_err(ApiError::internal)?;
    Ok(Json(serde_json::to_value(limits)?))
}

/// PUT /api/limits/sync — re-apply plan limits after a plan change.
pub async fn sync_limits(
    State(state): State<AppState>,
    Extension(user): Extension<AuthUser>,
) -> Result<Json<Value>, ApiError> {
    let sub = pen_core::db::billing::get_subscription_by_user(&state.db().main, &user.id).await?;
    let plan = sub
        .as_ref()
        .map(|s| pen_core::config::SubscriptionPlan::parse(&s.plan))
        .unwrap_or(pen_core::config::SubscriptionPlan::FreeUser);
    pen_core::db::billing::apply_plan_limits(&state.db().main, &user.id, plan.as_str())
        .await
        .map_err(ApiError::internal)?;
    Ok(Json(json!({ "success": true, "limits": plan_limits(plan) })))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CounterBody {
    pub resource_type: String,
    pub action: String,
    #[serde(default = "default_qty")]
    pub quantity: i32,
}

fn default_qty() -> i32 {
    1
}

/// POST /api/limits/increment — record a resource usage bump.
pub async fn increment(
    State(state): State<AppState>,
    Extension(user): Extension<AuthUser>,
    Json(body): Json<CounterBody>,
) -> Result<Json<Value>, ApiError> {
    pen_core::db::billing::record_usage(
        &state.db().main,
        &user.id,
        &body.resource_type,
        &body.action,
        body.quantity,
        None,
    )
    .await
    .map_err(ApiError::internal)?;
    Ok(Json(json!({ "success": true })))
}

pub async fn decrement(
    State(state): State<AppState>,
    Extension(user): Extension<AuthUser>,
    Json(body): Json<CounterBody>,
) -> Result<Json<Value>, ApiError> {
    pen_core::db::billing::record_usage(
        &state.db().main,
        &user.id,
        &body.resource_type,
        &body.action,
        -body.quantity,
        None,
    )
    .await
    .map_err(ApiError::internal)?;
    Ok(Json(json!({ "success": true })))
}

/// GET /api/limits/can-create/:kind — quota gate for workspaces/quizzes/pages.
pub async fn can_create(
    State(state): State<AppState>,
    Extension(user): Extension<AuthUser>,
    Path(kind): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let limits = pen_core::db::users::get_or_create_limits(&state.db().main, &user.id)
        .await
        .map_err(ApiError::internal)?;
    let (used, limit) = match kind.as_str() {
        "workspace" => (limits.workspaces_used, limits.workspaces_limit),
        "custom-quiz" => (limits.custom_quizzes_used, limits.custom_quizzes_limit),
        "preset-sequence" => (limits.preset_sequences_used, limits.preset_sequences_limit),
        "advanced-quiz" => (limits.advanced_quizzes_used, limits.advanced_quizzes_limit),
        "page" => (limits.pages_used, limits.pages_limit),
        _ => return Err(ApiError::bad_request("UNKNOWN_RESOURCE", "Ressource inconnue")),
    };
    Ok(Json(json!({
        "canCreate": limit < 0 || used < limit,
        "used": used,
        "limit": limit,
    })))
}
