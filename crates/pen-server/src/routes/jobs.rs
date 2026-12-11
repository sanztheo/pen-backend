//! Job result routes (`/api/jobs/:jobId`) — BullMQ replacement via Redis.

use axum::extract::{Path, State};
use axum::extension::Extension;
use axum::Json;
use serde_json::{json, Value};

use pen_core::error::ApiError;
use pen_core::models::AuthUser;

use crate::state::AppState;

pub async fn get_job(
    State(state): State<AppState>,
    Extension(user): Extension<AuthUser>,
    Path(job_id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    // Job results are stored as `job:result:{userId}:{jobId}` (see `lib/jobResults.ts`).
    let key = format!("job:result:{}:{job_id}", user.id);
    match state.redis().get_json::<Value>(&key).await {
        Ok(Some(result)) => Ok(Json(json!({ "jobId": job_id, "status": "completed", "result": result }))),
        Ok(None) => {
            let pending: Option<Value> = state
                .redis()
                .get_json(&format!("job:status:{job_id}"))
                .await
                .unwrap_or(None);
            match pending {
                Some(status) => Ok(Json(json!({ "jobId": job_id, "status": status }))),
                None => Err(ApiError::not_found("JOB_NOT_FOUND", "Job introuvable")),
            }
        }
        Err(e) => Err(ApiError::internal(e)),
    }
}

pub async fn cancel_job(
    State(state): State<AppState>,
    Extension(user): Extension<AuthUser>,
    Path(job_id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let key = format!("job:status:{job_id}");
    // Only mark cancelled — the worker checks the status before running.
    let status: Option<Value> = state.redis().get_json(&key).await.unwrap_or(None);
    if status.is_none() {
        return Err(ApiError::not_found("JOB_NOT_FOUND", "Job introuvable"));
    }
    state
        .redis()
        .set_json(&key, &json!("cancelled"), Some(3600))
        .await
        .map_err(ApiError::internal)?;
    let _ = &user;
    Ok(Json(json!({ "success": true })))
}
