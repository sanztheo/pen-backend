//! Health endpoints (`/health`, `/health/db`).

use axum::extract::State;
use axum::Json;
use serde_json::json;

use crate::state::AppState;

pub async fn health() -> Json<serde_json::Value> {
    Json(json!({ "status": "ok" }))
}

pub async fn db_health(State(state): State<AppState>) -> Json<serde_json::Value> {
    let health = state.db().health_check().await;
    let redis_ok = state.redis().ping().await.unwrap_or(false);
    let ok = health.main_ok && health.embeddings_ok && redis_ok;
    Json(json!({
        "status": if ok { "ok" } else { "degraded" },
        "database": { "main": health.main_ok, "embeddings": health.embeddings_ok },
        "redis": redis_ok,
    }))
}
