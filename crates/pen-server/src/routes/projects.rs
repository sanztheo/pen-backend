//! Project routes (`/api/projects/*`).

use axum::extract::{Path, Query, State};
use axum::extension::Extension;
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Value};
use uuid::Uuid;

use pen_core::db::projects as db;
use pen_core::error::ApiError;
use pen_core::models::AuthUser;

use crate::middleware::ImpersonatedBy;
use crate::state::AppState;

use super::workspaces::require_access;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateBody {
    pub workspace_id: Uuid,
    pub name: String,
    pub description: Option<String>,
    pub parent_id: Option<Uuid>,
}

pub async fn create(
    State(state): State<AppState>,
    Extension(user): Extension<AuthUser>,
    Json(body): Json<CreateBody>,
) -> Result<Json<Value>, ApiError> {
    require_access(&state, body.workspace_id, &user.id).await?;
    let name = pen_core::utils::sanitize_text(&body.name, 255);
    if name.is_empty() {
        return Err(ApiError::bad_request("INVALID_NAME", "Nom de projet requis"));
    }
    let project = db::create(
        &state.db().main,
        body.workspace_id,
        &name,
        body.description.as_deref(),
        &user.id,
        body.parent_id,
    )
    .await?;
    Ok(Json(serde_json::to_value(project)?))
}

#[derive(Deserialize)]
pub struct ListQuery {
    #[serde(default)]
    pub include_archived: Option<bool>,
}

pub async fn list_by_workspace(
    State(state): State<AppState>,
    Extension(user): Extension<AuthUser>,
    Path(workspace_id): Path<Uuid>,
    Query(q): Query<ListQuery>,
) -> Result<Json<Value>, ApiError> {
    require_access(&state, workspace_id, &user.id).await?;
    let projects =
        db::list_by_workspace(&state.db().main, workspace_id, q.include_archived.unwrap_or(false)).await?;
    Ok(Json(json!({ "projects": projects })))
}

pub async fn get(
    State(state): State<AppState>,
    Extension(user): Extension<AuthUser>,
    Path(id): Path<Uuid>,
) -> Result<Json<Value>, ApiError> {
    let project = db::get(&state.db().main, id)
        .await?
        .ok_or_else(|| ApiError::not_found("PROJECT_NOT_FOUND", "Projet introuvable"))?;
    require_access(&state, project.workspace_id, &user.id).await?;
    Ok(Json(serde_json::to_value(project)?))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateBody {
    pub name: Option<String>,
    pub description: Option<String>,
}

pub async fn update(
    State(state): State<AppState>,
    Extension(user): Extension<AuthUser>,
    Path(id): Path<Uuid>,
    Json(body): Json<UpdateBody>,
) -> Result<Json<Value>, ApiError> {
    let project = db::get(&state.db().main, id)
        .await?
        .ok_or_else(|| ApiError::not_found("PROJECT_NOT_FOUND", "Projet introuvable"))?;
    require_access(&state, project.workspace_id, &user.id).await?;
    let updated = db::update(&state.db().main, id, body.name.as_deref(), body.description.as_deref()).await?;
    Ok(Json(serde_json::to_value(updated)?))
}

pub async fn delete(
    State(state): State<AppState>,
    Extension(user): Extension<AuthUser>,
    impersonation: Option<Extension<ImpersonatedBy>>,
    Path(id): Path<Uuid>,
) -> Result<Json<Value>, ApiError> {
    if impersonation.is_some() {
        return Err(ApiError::forbidden(
            "IMPERSONATION_BLOCKED",
            "This action is not allowed during impersonation",
        ));
    }
    let project = db::get(&state.db().main, id)
        .await?
        .ok_or_else(|| ApiError::not_found("PROJECT_NOT_FOUND", "Projet introuvable"))?;
    require_access(&state, project.workspace_id, &user.id).await?;
    db::delete(&state.db().main, id).await?;
    Ok(Json(json!({ "success": true })))
}

pub async fn restore(
    State(state): State<AppState>,
    Extension(user): Extension<AuthUser>,
    Path(id): Path<Uuid>,
) -> Result<Json<Value>, ApiError> {
    let project = db::get(&state.db().main, id)
        .await?
        .ok_or_else(|| ApiError::not_found("PROJECT_NOT_FOUND", "Projet introuvable"))?;
    require_access(&state, project.workspace_id, &user.id).await?;
    let restored = db::restore(&state.db().main, id).await?;
    Ok(Json(serde_json::to_value(restored)?))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PinBody {
    pub is_pinned: bool,
}

pub async fn pin(
    State(state): State<AppState>,
    Extension(user): Extension<AuthUser>,
    Path(id): Path<Uuid>,
    Json(body): Json<PinBody>,
) -> Result<Json<Value>, ApiError> {
    let project = db::get(&state.db().main, id)
        .await?
        .ok_or_else(|| ApiError::not_found("PROJECT_NOT_FOUND", "Projet introuvable"))?;
    require_access(&state, project.workspace_id, &user.id).await?;
    let updated = db::set_pinned(&state.db().main, id, body.is_pinned).await?;
    Ok(Json(serde_json::to_value(updated)?))
}
