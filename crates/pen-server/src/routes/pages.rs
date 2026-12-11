//! Page routes (`/api/pages/*`) — CRUD, trash, content, icons.

use axum::extract::{Path, Query, State};
use axum::extension::Extension;
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Value};
use uuid::Uuid;

use pen_core::db::pages as db;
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

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateBody {
    pub workspace_id: Uuid,
    pub project_id: Option<Uuid>,
    pub parent_id: Option<Uuid>,
    pub title: String,
    pub icon: Option<String>,
    pub icon_color: Option<String>,
    pub content: Option<Value>,
}

pub async fn create(
    State(state): State<AppState>,
    Extension(user): Extension<AuthUser>,
    Json(body): Json<CreateBody>,
) -> Result<Json<Value>, ApiError> {
    require_access(&state, body.workspace_id, &user.id).await?;
    let title = pen_core::utils::sanitize_text(&body.title, 255);
    if title.is_empty() {
        return Err(ApiError::bad_request("INVALID_TITLE", "Titre de page requis"));
    }
    let page = db::create(
        &state.db().main,
        body.workspace_id,
        body.project_id,
        body.parent_id,
        &user.id,
        &title,
        body.icon.as_deref(),
        body.icon_color.as_deref(),
        body.content.as_ref(),
    )
    .await?;
    Ok(Json(serde_json::to_value(page)?))
}

pub async fn get(
    State(state): State<AppState>,
    Extension(user): Extension<AuthUser>,
    Path(id): Path<Uuid>,
) -> Result<Json<Value>, ApiError> {
    let page = load_page(&state, id).await?;
    require_access(&state, page.workspace_id, &user.id).await?;
    Ok(Json(serde_json::to_value(page)?))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateBody {
    pub title: Option<String>,
    pub icon: Option<String>,
    pub icon_color: Option<String>,
    pub content: Option<Value>,
    pub parent_id: Option<Uuid>,
    pub project_id: Option<Uuid>,
}

pub async fn update(
    State(state): State<AppState>,
    Extension(user): Extension<AuthUser>,
    Path(id): Path<Uuid>,
    Json(body): Json<UpdateBody>,
) -> Result<Json<Value>, ApiError> {
    let page = load_page(&state, id).await?;
    require_access(&state, page.workspace_id, &user.id).await?;
    let title = body
        .title
        .as_deref()
        .map(|t| pen_core::utils::sanitize_text(t, 255));
    let updated = db::update(
        &state.db().main,
        id,
        title.as_deref(),
        body.icon.as_deref(),
        body.icon_color.as_deref(),
        body.content.as_ref(),
        body.parent_id,
        body.project_id,
    )
    .await?;
    Ok(Json(serde_json::to_value(updated)?))
}

pub async fn delete(
    State(state): State<AppState>,
    Extension(user): Extension<AuthUser>,
    impersonation: Option<Extension<ImpersonatedBy>>,
    Path(id): Path<Uuid>,
) -> Result<Json<Value>, ApiError> {
    no_impersonation(&impersonation)?;
    let page = load_page(&state, id).await?;
    require_access(&state, page.workspace_id, &user.id).await?;
    // Hard delete (moves subtree to purge) — GDPR audit written by purge_subtree.
    let ids = db::subtree_ids(&state.db().main, id).await?;
    pen_core::db::pages::purge_subtree(
        &state.db().main,
        page.workspace_id,
        Some(&user.id),
        "delete",
        &[id],
    )
    .await?;
    let _ = ids;
    Ok(Json(json!({ "success": true })))
}

/// Move to trash.
pub async fn archive(
    State(state): State<AppState>,
    Extension(user): Extension<AuthUser>,
    Path(id): Path<Uuid>,
) -> Result<Json<Value>, ApiError> {
    let page = load_page(&state, id).await?;
    require_access(&state, page.workspace_id, &user.id).await?;
    let archived = db::archive(&state.db().main, id).await?;
    Ok(Json(serde_json::to_value(archived)?))
}

pub async fn restore(
    State(state): State<AppState>,
    Extension(user): Extension<AuthUser>,
    Path(id): Path<Uuid>,
) -> Result<Json<Value>, ApiError> {
    let page = load_page(&state, id).await?;
    require_access(&state, page.workspace_id, &user.id).await?;
    let restored = db::restore(&state.db().main, id).await?;
    Ok(Json(serde_json::to_value(restored)?))
}

pub async fn trash(
    State(state): State<AppState>,
    Extension(user): Extension<AuthUser>,
    Query(q): Query<WorkspaceQuery>,
) -> Result<Json<Value>, ApiError> {
    require_access(&state, q.workspace_id, &user.id).await?;
    let pages = db::list_by_workspace(&state.db().main, q.workspace_id, true).await?;
    let trashed: Vec<_> = pages.into_iter().filter(|p| p.is_archived).collect();
    Ok(Json(json!({ "pages": trashed })))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceQuery {
    pub workspace_id: Uuid,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BulkDeleteBody {
    pub workspace_id: Uuid,
    pub root_ids: Vec<Uuid>,
}

/// GDPR-durable bulk trash deletion (writes `deletion_audit_log`).
pub async fn bulk_delete(
    State(state): State<AppState>,
    Extension(user): Extension<AuthUser>,
    Json(body): Json<BulkDeleteBody>,
) -> Result<Json<Value>, ApiError> {
    require_access(&state, body.workspace_id, &user.id).await?;
    let audit = pen_core::db::pages::purge_subtree(
        &state.db().main,
        body.workspace_id,
        Some(&user.id),
        "bulk_delete",
        &body.root_ids,
    )
    .await?;
    Ok(Json(json!({ "success": true, "audit": audit })))
}

/// Empty trash: purge every archived root in the workspace.
pub async fn empty_trash(
    State(state): State<AppState>,
    Extension(user): Extension<AuthUser>,
    impersonation: Option<Extension<ImpersonatedBy>>,
    Query(q): Query<WorkspaceQuery>,
) -> Result<Json<Value>, ApiError> {
    no_impersonation(&impersonation)?;
    require_access(&state, q.workspace_id, &user.id).await?;
    let pages = db::list_by_workspace(&state.db().main, q.workspace_id, true).await?;
    let roots: Vec<Uuid> = pages
        .into_iter()
        .filter(|p| p.is_archived && Some(p.id) == p.archived_root_id)
        .map(|p| p.id)
        .collect();
    let audit = pen_core::db::pages::purge_subtree(
        &state.db().main,
        q.workspace_id,
        Some(&user.id),
        "empty_trash",
        &roots,
    )
    .await?;
    Ok(Json(json!({ "success": true, "audit": audit })))
}

/// Purge pages archived >30 days (was the emptyTrash cron job).
pub async fn cleanup_archived(
    State(state): State<AppState>,
    Extension(user): Extension<AuthUser>,
    Query(q): Query<WorkspaceQuery>,
) -> Result<Json<Value>, ApiError> {
    require_access(&state, q.workspace_id, &user.id).await?;
    let audit = pen_core::db::pages::purge_expired_trash(&state.db().main, q.workspace_id).await?;
    Ok(Json(json!({ "success": true, "audit": audit })))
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
    let page = load_page(&state, id).await?;
    require_access(&state, page.workspace_id, &user.id).await?;
    let updated = db::set_pinned(&state.db().main, id, body.is_pinned).await?;
    Ok(Json(serde_json::to_value(updated)?))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IconBody {
    pub icon: Option<String>,
    pub icon_color: Option<String>,
}

pub async fn icon(
    State(state): State<AppState>,
    Extension(user): Extension<AuthUser>,
    Path(id): Path<Uuid>,
    Json(body): Json<IconBody>,
) -> Result<Json<Value>, ApiError> {
    let page = load_page(&state, id).await?;
    require_access(&state, page.workspace_id, &user.id).await?;
    let updated = db::update(
        &state.db().main,
        id,
        None,
        body.icon.as_deref(),
        body.icon_color.as_deref(),
        None,
        None,
        None,
    )
    .await?;
    Ok(Json(serde_json::to_value(updated)?))
}

pub async fn get_blocknote(
    State(state): State<AppState>,
    Extension(user): Extension<AuthUser>,
    Path(page_id): Path<Uuid>,
) -> Result<Json<Value>, ApiError> {
    let page = load_page(&state, page_id).await?;
    require_access(&state, page.workspace_id, &user.id).await?;
    Ok(Json(json!({ "content": page.block_note_content })))
}

pub async fn put_blocknote(
    State(state): State<AppState>,
    Extension(user): Extension<AuthUser>,
    Path(page_id): Path<Uuid>,
    Json(body): Json<Value>,
) -> Result<Json<Value>, ApiError> {
    let page = load_page(&state, page_id).await?;
    require_access(&state, page.workspace_id, &user.id).await?;
    let content = body.get("content").cloned().unwrap_or(body.clone());
    let updated = db::save_content_with_snapshot(&state.db().main, page_id, &content).await?;
    // Invalidate AI context caches for this page.
    let _ = state
        .redis()
        .invalidate_blocknote_cache(&page_id.to_string())
        .await;
    Ok(Json(serde_json::to_value(updated)?))
}

pub async fn recent(
    State(state): State<AppState>,
    Extension(user): Extension<AuthUser>,
) -> Result<Json<Value>, ApiError> {
    // Recently edited pages across the user's workspaces.
    let workspaces = pen_core::db::workspaces::list_for_user(&state.db().main, &user.id).await?;
    let mut recent = Vec::new();
    for ws in workspaces {
        let mut pages = db::list_by_workspace(&state.db().main, ws.id, false).await?;
        recent.append(&mut pages);
    }
    recent.sort_by(|a, b| b.updated_at.cmp(&a.updated_at));
    recent.truncate(20);
    Ok(Json(json!({ "pages": recent })))
}

#[derive(Deserialize)]
pub struct SearchQuery {
    pub q: String,
    #[serde(default)]
    pub workspace_id: Option<Uuid>,
}

pub async fn search(
    State(state): State<AppState>,
    Extension(user): Extension<AuthUser>,
    Query(q): Query<SearchQuery>,
) -> Result<Json<Value>, ApiError> {
    let pattern = format!("%{}%", q.q.replace('%', "").replace('_', ""));
    let rows = db::search(&state.db().main, q.workspace_id, &pattern).await?;
    Ok(Json(json!({ "pages": rows })))
}

pub async fn list_by_project(
    State(state): State<AppState>,
    Extension(user): Extension<AuthUser>,
    Path(project_id): Path<Uuid>,
) -> Result<Json<Value>, ApiError> {
    let project = pen_core::db::projects::get(&state.db().main, project_id)
        .await?
        .ok_or_else(|| ApiError::not_found("PROJECT_NOT_FOUND", "Projet introuvable"))?;
    require_access(&state, project.workspace_id, &user.id).await?;
    let pages = db::list_by_project(&state.db().main, project_id).await?;
    Ok(Json(json!({ "pages": pages })))
}

async fn load_page(state: &AppState, id: Uuid) -> Result<pen_core::models::Page, ApiError> {
    db::get(&state.db().main, id)
        .await?
        .ok_or_else(|| ApiError::not_found("PAGE_NOT_FOUND", "Page introuvable"))
}
