//! Product updates (`/api/updates`).

use axum::extract::State;
use axum::Json;
use serde_json::json;

use pen_core::db::misc as db;
use pen_core::error::ApiError;

use crate::state::AppState;

pub async fn list(State(state): State<AppState>) -> Result<Json<serde_json::Value>, ApiError> {
    let rows = db::list_updates(&state.db().main).await?;
    Ok(Json(json!({ "updates": rows })))
}
