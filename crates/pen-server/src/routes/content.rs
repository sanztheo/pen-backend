//! Simplified content API (`/api/content/*`) — workspace overview + mixed
//! project/page CRUD (port of `src/routes/content.ts`).

use axum::extract::{Path, State};
use axum::extension::Extension;
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Value};
use uuid::Uuid;

use pen_core::error::ApiError;
use pen_core::models::AuthUser;

use crate::middleware::ImpersonatedBy;
use crate::state::AppState;

use super::workspaces::require_access;

fn no_impersonation(impersonation: &Option<Extension<ImpersonatedBy>>) -> Result<(), ApiError> {
    if impersonation.is_some() {
        return Err(ApiError::forbidden(
            "IMPERSONATION_BLOCKED",
            "This action is not allowed during impersonation",
        ));
    }
    Ok(())
}

/// GET /api/content — full tree of the user's default workspace.
pub async fn overview(State(state): State<AppState>, Extension(user): Extension<AuthUser>) -> Result<Json<Value>, ApiError> {
    let workspaces = pen_core::db::workspaces::list_for_user(&state.db().main, &user.id).await?;
    let first = workspaces.first().cloned();
    let mut payload = json!({ "workspaces": workspaces });
    if let Some(ws) = first {
        let projects = pen_core::db::projects::list_by_workspace(&state.db().main, ws.id, false).await?;
        let pages = pen_core::db::pages::list_by_workspace(&state.db().main, ws.id, false).await?;
        payload["workspace"] = serde_json::to_value(ws)?;
        payload["projects"] = serde_json::to_value(projects)?;
        payload["pages"] = serde_json::to_value(pages)?;
    }
    Ok(Json(payload))
}

/// GET /api/content/workspace?workspaceId=…
pub async fn workspace_overview(
    State(state): State<AppState>,
    Extension(user): Extension<AuthUser>,
    axum::extract::Query(q): axum::extract::Query<WorkspaceOpt>,
) -> Result<Json<Value>, ApiError> {
    let workspaces = pen_core::db::workspaces::list_for_user(&state.db().main, &user.id).await?;
    let ws = match q.workspace_id {
        Some(id) => {
            require_access(&state, id, &user.id).await?;
            pen_core::db::workspaces::get(&state.db().main, id)
                .await?
                .ok_or_else(|| ApiError::not_found("WORKSPACE_NOT_FOUND", "Workspace introuvable"))?
        }
        None => workspaces
            .first()
            .cloned()
            .ok_or_else(|| ApiError::not_found("NO_WORKSPACE", "Aucun workspace"))?,
    };
    let projects = pen_core::db::projects::list_by_workspace(&state.db().main, ws.id, false).await?;
    let pages = pen_core::db::pages::list_by_workspace(&state.db().main, ws.id, false).await?;
    Ok(Json(json!({
        "workspace": ws,
        "projects": projects,
        "pages": pages,
    })))
}

#[derive(Deserialize)]
pub struct WorkspaceOpt {
    #[serde(default)]
    pub workspace_id: Option<Uuid>,
}

pub async fn projects(
    State(state): State<AppState>,
    Extension(user): Extension<AuthUser>,
    axum::extract::Query(q): axum::extract::Query<WorkspaceOpt>,
) -> Result<Json<Value>, ApiError> {
    let workspace_id = resolve_workspace(&state, &user, q.workspace_id).await?;
    let projects = pen_core::db::projects::list_by_workspace(&state.db().main, workspace_id, false).await?;
    Ok(Json(json!({ "projects": projects })))
}

pub async fn pages(
    State(state): State<AppState>,
    Extension(user): Extension<AuthUser>,
    axum::extract::Query(q): axum::extract::Query<WorkspaceOpt>,
) -> Result<Json<Value>, ApiError> {
    let workspace_id = resolve_workspace(&state, &user, q.workspace_id).await?;
    let pages = pen_core::db::pages::list_by_workspace(&state.db().main, workspace_id, false).await?;
    Ok(Json(json!({ "pages": pages })))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateProjectBody {
    pub workspace_id: Option<Uuid>,
    pub name: String,
    pub description: Option<String>,
    pub parent_id: Option<Uuid>,
}

pub async fn create_project(
    State(state): State<AppState>,
    Extension(user): Extension<AuthUser>,
    Json(body): Json<CreateProjectBody>,
) -> Result<Json<Value>, ApiError> {
    let workspace_id = resolve_workspace(&state, &user, body.workspace_id).await?;
    let name = pen_core::utils::sanitize_text(&body.name, 255);
    if name.is_empty() {
        return Err(ApiError::bad_request("INVALID_NAME", "Nom de projet requis"));
    }
    let project = pen_core::db::projects::create(
        &state.db().main,
        workspace_id,
        &name,
        body.description.as_deref(),
        &user.id,
        body.parent_id,
    )
    .await?;
    Ok(Json(serde_json::to_value(project)?))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreatePageBody {
    pub workspace_id: Option<Uuid>,
    pub project_id: Option<Uuid>,
    pub parent_id: Option<Uuid>,
    pub title: String,
    pub content: Option<Value>,
}

pub async fn create_page(
    State(state): State<AppState>,
    Extension(user): Extension<AuthUser>,
    Json(body): Json<CreatePageBody>,
) -> Result<Json<Value>, ApiError> {
    let workspace_id = resolve_workspace(&state, &user, body.workspace_id).await?;
    let title = pen_core::utils::sanitize_text(&body.title, 255);
    if title.is_empty() {
        return Err(ApiError::bad_request("INVALID_TITLE", "Titre de page requis"));
    }
    let page = pen_core::db::pages::create(
        &state.db().main,
        workspace_id,
        body.project_id,
        body.parent_id,
        &user.id,
        &title,
        None,
        None,
        body.content.as_ref(),
    )
    .await?;
    Ok(Json(serde_json::to_value(page)?))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateProjectBody {
    pub name: Option<String>,
    pub description: Option<String>,
}

pub async fn update_project(
    State(state): State<AppState>,
    Extension(user): Extension<AuthUser>,
    Path(id): Path<Uuid>,
    Json(body): Json<UpdateProjectBody>,
) -> Result<Json<Value>, ApiError> {
    let project = pen_core::db::projects::get(&state.db().main, id)
        .await?
        .ok_or_else(|| ApiError::not_found("PROJECT_NOT_FOUND", "Projet introuvable"))?;
    require_access(&state, project.workspace_id, &user.id).await?;
    let updated =
        pen_core::db::projects::update(&state.db().main, id, body.name.as_deref(), body.description.as_deref()).await?;
    Ok(Json(serde_json::to_value(updated)?))
}

pub async fn delete_project(
    State(state): State<AppState>,
    Extension(user): Extension<AuthUser>,
    impersonation: Option<Extension<ImpersonatedBy>>,
    Path(id): Path<Uuid>,
) -> Result<Json<Value>, ApiError> {
    no_impersonation(&impersonation)?;
    let project = pen_core::db::projects::get(&state.db().main, id)
        .await?
        .ok_or_else(|| ApiError::not_found("PROJECT_NOT_FOUND", "Projet introuvable"))?;
    require_access(&state, project.workspace_id, &user.id).await?;
    pen_core::db::projects::delete(&state.db().main, id).await?;
    Ok(Json(json!({ "success": true })))
}

pub async fn delete_page(
    State(state): State<AppState>,
    Extension(user): Extension<AuthUser>,
    impersonation: Option<Extension<ImpersonatedBy>>,
    Path(id): Path<Uuid>,
) -> Result<Json<Value>, ApiError> {
    no_impersonation(&impersonation)?;
    let page = pen_core::db::pages::get(&state.db().main, id)
        .await?
        .ok_or_else(|| ApiError::not_found("PAGE_NOT_FOUND", "Page introuvable"))?;
    require_access(&state, page.workspace_id, &user.id).await?;
    pen_core::db::pages::purge_subtree(
        &state.db().main,
        page.workspace_id,
        Some(&user.id),
        "delete",
        &[id],
    )
    .await?;
    Ok(Json(json!({ "success": true })))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PinBody {
    pub is_pinned: bool,
}

pub async fn pin_project(
    State(state): State<AppState>,
    Extension(user): Extension<AuthUser>,
    Path(id): Path<Uuid>,
    Json(body): Json<PinBody>,
) -> Result<Json<Value>, ApiError> {
    let project = pen_core::db::projects::get(&state.db().main, id)
        .await?
        .ok_or_else(|| ApiError::not_found("PROJECT_NOT_FOUND", "Projet introuvable"))?;
    require_access(&state, project.workspace_id, &user.id).await?;
    let updated = pen_core::db::projects::set_pinned(&state.db().main, id, body.is_pinned).await?;
    Ok(Json(serde_json::to_value(updated)?))
}

pub async fn pin_page(
    State(state): State<AppState>,
    Extension(user): Extension<AuthUser>,
    Path(id): Path<Uuid>,
    Json(body): Json<PinBody>,
) -> Result<Json<Value>, ApiError> {
    let page = pen_core::db::pages::get(&state.db().main, id)
        .await?
        .ok_or_else(|| ApiError::not_found("PAGE_NOT_FOUND", "Page introuvable"))?;
    require_access(&state, page.workspace_id, &user.id).await?;
    let updated = pen_core::db::pages::set_pinned(&state.db().main, id, body.is_pinned).await?;
    Ok(Json(serde_json::to_value(updated)?))
}

async fn resolve_workspace(
    state: &AppState,
    user: &AuthUser,
    requested: Option<Uuid>,
) -> Result<Uuid, ApiError> {
    if let Some(id) = requested {
        require_access(state, id, &user.id).await?;
        return Ok(id);
    }
    let workspaces = pen_core::db::workspaces::list_for_user(&state.db().main, &user.id).await?;
    workspaces
        .first()
        .map(|w| w.id)
        .ok_or_else(|| ApiError::not_found("NO_WORKSPACE", "Aucun workspace"))
}
