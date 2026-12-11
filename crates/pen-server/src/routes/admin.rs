//! Admin routes (`/api/admin/*`) — dashboard, users, notes, alerts, impersonation.

use axum::extract::{Path, State};
use axum::extension::Extension;
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Value};

use pen_core::auth::ImpersonationService;
use pen_core::db::misc as misc_db;
use pen_core::error::ApiError;
use pen_core::models::AuthUser;

use crate::state::AppState;

/// Guards every admin route (parity with `requireAdmin` middleware).
fn require_admin(user: &AuthUser) -> Result<(), ApiError> {
    if user.is_admin {
        Ok(())
    } else {
        Err(ApiError::forbidden("ADMIN_REQUIRED", "Accès admin requis"))
    }
}

pub async fn check_admin(Extension(user): Extension<AuthUser>) -> Json<Value> {
    Json(json!({ "isAdmin": user.is_admin }))
}

pub async fn health(State(state): State<AppState>) -> Json<Value> {
    let health = state.db().health_check().await;
    Json(json!({
        "database": { "main": health.main_ok, "embeddings": health.embeddings_ok },
        "redis": state.redis().ping().await.unwrap_or(false),
    }))
}

pub async fn dashboard(
    State(state): State<AppState>,
    Extension(user): Extension<AuthUser>,
) -> Result<Json<Value>, ApiError> {
    require_admin(&user)?;
    let stats = misc_db::admin_dashboard_stats(&state.db().main)
        .await
        .map_err(ApiError::internal)?;
    let trends = misc_db::admin_signup_trends(&state.db().main, 30)
        .await
        .map_err(ApiError::internal)?;
    Ok(Json(json!({ "stats": stats, "trends": trends })))
}

#[derive(Deserialize)]
pub struct ListUsersQuery {
    #[serde(default)]
    pub q: Option<String>,
    #[serde(default = "default_page_size")]
    pub limit: i64,
}

fn default_page_size() -> i64 {
    50
}

pub async fn list_users(
    State(state): State<AppState>,
    Extension(user): Extension<AuthUser>,
    axum::extract::Query(q): axum::extract::Query<ListUsersQuery>,
) -> Result<Json<Value>, ApiError> {
    require_admin(&user)?;
    let pattern = format!("%{}%", q.q.unwrap_or_default().replace('%', ""));
    let rows = sqlx::query_as::<_, (String, String, String, String, bool, String)>(
        r#"SELECT id, email, first_name, last_name, is_active, beta_status::text
           FROM users
           WHERE email ILIKE $1 OR first_name ILIKE $1 OR last_name ILIKE $1
           ORDER BY created_at DESC LIMIT $2"#,
    )
    .bind(&pattern)
    .bind(q.limit.clamp(1, 200))
    .fetch_all(&state.db().main)
    .await
    .map_err(ApiError::internal)?;
    let users: Vec<Value> = rows
        .into_iter()
        .map(|(id, email, first, last, is_active, beta)| {
            json!({
                "id": id, "email": email, "firstName": first, "lastName": last,
                "isActive": is_active, "betaStatus": beta,
            })
        })
        .collect();
    Ok(Json(json!({ "users": users })))
}

pub async fn user_quizzes(
    State(state): State<AppState>,
    Extension(user): Extension<AuthUser>,
    Path(user_id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    require_admin(&user)?;
    let rows = sqlx::query_as::<_, (String, String, bool, String)>(
        "SELECT id::text, title, is_completed, created_at::text FROM quizzes WHERE user_id = $1 ORDER BY created_at DESC LIMIT 100",
    )
    .bind(&user_id)
    .fetch_all(&state.db().main)
    .await
    .map_err(ApiError::internal)?;
    let quizzes: Vec<Value> = rows
        .into_iter()
        .map(|(id, title, done, created)| {
            json!({ "id": id, "title": title, "isCompleted": done, "createdAt": created })
        })
        .collect();
    Ok(Json(json!({ "quizzes": quizzes })))
}

pub async fn get_notes(
    State(state): State<AppState>,
    Extension(user): Extension<AuthUser>,
    Path(user_id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    require_admin(&user)?;
    let rows = sqlx::query_as::<_, (String, String, String)>(
        "SELECT id::text, content, created_at::text FROM admin_notes WHERE user_id = $1 ORDER BY created_at DESC LIMIT 100",
    )
    .bind(&user_id)
    .fetch_all(&state.db().main)
    .await
    .map_err(ApiError::internal)?;
    let notes: Vec<Value> = rows
        .into_iter()
        .map(|(id, content, created)| json!({ "id": id, "content": content, "createdAt": created }))
        .collect();
    Ok(Json(json!({ "notes": notes })))
}

#[derive(Deserialize)]
pub struct NoteBody {
    pub content: String,
}

pub async fn create_note(
    State(state): State<AppState>,
    Extension(user): Extension<AuthUser>,
    Path(user_id): Path<String>,
    Json(body): Json<NoteBody>,
) -> Result<Json<Value>, ApiError> {
    require_admin(&user)?;
    let content = pen_core::utils::sanitize_text(&body.content, 2000);
    let row = sqlx::query_scalar::<_, String>(
        "INSERT INTO admin_notes (id, user_id, admin_id, content, created_at, updated_at) VALUES (gen_random_uuid(), $1, $2, $3, now(), now()) RETURNING id::text",
    )
    .bind(&user_id)
    .bind(&user.id)
    .bind(&content)
    .fetch_one(&state.db().main)
    .await
    .map_err(ApiError::internal)?;
    Ok(Json(json!({ "id": row, "content": content })))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToggleStatusBody {
    pub is_active: Option<bool>,
}

pub async fn toggle_status(
    State(state): State<AppState>,
    Extension(user): Extension<AuthUser>,
    Path(user_id): Path<String>,
    Json(body): Json<ToggleStatusBody>,
) -> Result<Json<Value>, ApiError> {
    require_admin(&user)?;
    let target = pen_core::db::users::get_user(&state.db().main, &user_id)
        .await
        .map_err(ApiError::internal)?
        .ok_or_else(|| ApiError::not_found("USER_NOT_FOUND", "Utilisateur introuvable"))?;
    let updated = pen_core::db::users::toggle_user_status(
        &state.db().main,
        &user_id,
        body.is_active.unwrap_or(!target.is_active),
    )
    .await
    .map_err(ApiError::internal)?;
    Ok(Json(serde_json::to_value(updated)?))
}

pub async fn alerts(
    State(state): State<AppState>,
    Extension(user): Extension<AuthUser>,
) -> Result<Json<Value>, ApiError> {
    require_admin(&user)?;
    let rows = sqlx::query_as::<_, (String, String, String, bool)>(
        "SELECT id::text, type::text, message, acknowledged FROM admin_alerts ORDER BY created_at DESC LIMIT 100",
    )
    .fetch_all(&state.db().main)
    .await
    .map_err(ApiError::internal)?;
    let alerts: Vec<Value> = rows
        .into_iter()
        .map(|(id, ty, message, ack)| {
            json!({ "id": id, "type": ty, "message": message, "acknowledged": ack })
        })
        .collect();
    Ok(Json(json!({ "alerts": alerts })))
}

pub async fn acknowledge_alert(
    State(state): State<AppState>,
    Extension(user): Extension<AuthUser>,
    Path(id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    require_admin(&user)?;
    sqlx::query(
        "UPDATE admin_alerts SET acknowledged = true, acknowledged_by = $2, acknowledged_at = now() WHERE id = $1",
    )
    .bind(&id)
    .bind(&user.id)
    .execute(&state.db().main)
    .await
    .map_err(ApiError::internal)?;
    Ok(Json(json!({ "success": true })))
}

#[derive(Deserialize)]
pub struct ImpersonateBody {
    #[serde(default)]
    pub ttl_minutes: Option<i64>,
}

/// POST /api/admin/impersonate/:userId — mint an impersonation token.
pub async fn start_impersonation(
    State(state): State<AppState>,
    Extension(user): Extension<AuthUser>,
    Path(user_id): Path<String>,
    Json(body): Json<ImpersonateBody>,
) -> Result<Json<Value>, ApiError> {
    require_admin(&user)?;
    let target = pen_core::db::users::get_user(&state.db().main, &user_id)
        .await
        .map_err(ApiError::internal)?
        .ok_or_else(|| ApiError::not_found("USER_NOT_FOUND", "Utilisateur introuvable"))?;
    let ttl = body.ttl_minutes.unwrap_or(60).clamp(5, 480) * 60;
    let token = ImpersonationService::sign(&target.id, &user.id, ttl)
        .map_err(|e| ApiError::internal(e))?;
    tracing::warn!(admin = %user.id, target = %target.id, "[ADMIN] impersonation started");
    Ok(Json(json!({ "token": token, "targetUserId": target.id })))
}

pub async fn end_impersonation(Extension(user): Extension<AuthUser>) -> Json<Value> {
    tracing::warn!(admin = %user.id, "[ADMIN] impersonation ended");
    Json(json!({ "success": true }))
}
