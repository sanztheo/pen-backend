//! Workspace routes (`/api/workspaces/*`).

use axum::extract::{Path, State};
use axum::extension::Extension;
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Value};
use uuid::Uuid;

use pen_core::db::workspaces as db;
use pen_core::error::ApiError;
use pen_core::models::AuthUser;

use crate::middleware::ImpersonatedBy;
use crate::state::AppState;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateBody {
    pub name: String,
    pub description: Option<String>,
    pub color: Option<String>,
}

pub async fn create(
    State(state): State<AppState>,
    Extension(user): Extension<AuthUser>,
    Json(body): Json<CreateBody>,
) -> Result<Json<Value>, ApiError> {
    let name = pen_core::utils::sanitize_text(&body.name, 255);
    if name.is_empty() {
        return Err(ApiError::bad_request("INVALID_NAME", "Nom de workspace requis"));
    }
    // Quota: workspacesLimit from user_limits (-1 = unlimited).
    let limits = pen_core::db::users::get_or_create_limits(&state.db().main, &user.id)
        .await
        .map_err(ApiError::internal)?;
    if limits.workspaces_limit >= 0 && limits.workspaces_used >= limits.workspaces_limit {
        return Err(ApiError::forbidden(
            "WORKSPACE_LIMIT_REACHED",
            "Limite de workspaces atteinte pour votre plan",
        ));
    }

    let ws = db::create(
        &state.db().main,
        &user.id,
        &name,
        body.description.as_deref(),
        body.color.as_deref(),
    )
    .await?;
    Ok(Json(serde_json::to_value(ws)?))
}

pub async fn list(State(state): State<AppState>, Extension(user): Extension<AuthUser>) -> Result<Json<Value>, ApiError> {
    let list = db::list_for_user(&state.db().main, &user.id).await?;
    Ok(Json(json!({ "workspaces": list })))
}

pub async fn get(
    State(state): State<AppState>,
    Extension(user): Extension<AuthUser>,
    Path(id): Path<Uuid>,
) -> Result<Json<Value>, ApiError> {
    require_access(&state, id, &user.id).await?;
    let ws = db::get(&state.db().main, id)
        .await?
        .ok_or_else(|| ApiError::not_found("WORKSPACE_NOT_FOUND", "Workspace introuvable"))?;
    Ok(Json(serde_json::to_value(ws)?))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateBody {
    pub name: Option<String>,
    pub description: Option<String>,
    pub color: Option<String>,
}

pub async fn update(
    State(state): State<AppState>,
    Extension(user): Extension<AuthUser>,
    Path(id): Path<Uuid>,
    Json(body): Json<UpdateBody>,
) -> Result<Json<Value>, ApiError> {
    require_owner(&state, id, &user.id).await?;
    let ws = db::update(
        &state.db().main,
        id,
        body.name.as_deref(),
        body.description.as_deref(),
        body.color.as_deref(),
    )
    .await?;
    Ok(Json(serde_json::to_value(ws)?))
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
    require_owner(&state, id, &user.id).await?;
    db::delete(&state.db().main, id).await?;
    Ok(Json(json!({ "success": true })))
}

pub async fn pages(
    State(state): State<AppState>,
    Extension(user): Extension<AuthUser>,
    Path(id): Path<Uuid>,
) -> Result<Json<Value>, ApiError> {
    require_access(&state, id, &user.id).await?;
    let pages = pen_core::db::pages::list_by_workspace(&state.db().main, id, false).await?;
    Ok(Json(json!({ "pages": pages })))
}

pub async fn members(
    State(state): State<AppState>,
    Extension(user): Extension<AuthUser>,
    Path(id): Path<Uuid>,
) -> Result<Json<Value>, ApiError> {
    require_access(&state, id, &user.id).await?;
    let members = db::list_members(&state.db().main, id).await?;
    Ok(Json(json!({ "members": members })))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AddMemberBody {
    pub user_id: String,
    pub role: Option<String>,
}

pub async fn add_member(
    State(state): State<AppState>,
    Extension(user): Extension<AuthUser>,
    Path(id): Path<Uuid>,
    Json(body): Json<AddMemberBody>,
) -> Result<Json<Value>, ApiError> {
    require_owner(&state, id, &user.id).await?;
    let member = db::add_member(
        &state.db().main,
        id,
        &body.user_id,
        body.role.as_deref().unwrap_or("member"),
        &user.id,
    )
    .await?;
    Ok(Json(serde_json::to_value(member)?))
}

pub async fn remove_member(
    State(state): State<AppState>,
    Extension(user): Extension<AuthUser>,
    Path((id, user_id)): Path<(Uuid, String)>,
) -> Result<Json<Value>, ApiError> {
    require_owner(&state, id, &user.id).await?;
    db::remove_member(&state.db().main, id, &user_id).await?;
    Ok(Json(json!({ "success": true })))
}

/// Access check used across workspace-scoped routes (port of
/// `middlewares/workspaceAccess.ts`).
pub async fn require_access(state: &AppState, workspace_id: Uuid, user_id: &str) -> Result<(), ApiError> {
    let ok = db::has_access(&state.db().main, workspace_id, user_id).await?;
    if ok {
        Ok(())
    } else {
        Err(ApiError::forbidden(
            "WORKSPACE_ACCESS_DENIED",
            "Accès au workspace refusé",
        ))
    }
}

pub async fn require_owner(state: &AppState, workspace_id: Uuid, user_id: &str) -> Result<(), ApiError> {
    let ok = db::is_owner(&state.db().main, workspace_id, user_id).await?;
    if ok {
        Ok(())
    } else {
        Err(ApiError::forbidden(
            "WORKSPACE_OWNER_REQUIRED",
            "Seul le propriétaire peut effectuer cette action",
        ))
    }
}
