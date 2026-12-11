//! Conversation routes (`/api/conversations/*`).

use axum::extract::{Path, Query, State};
use axum::extension::Extension;
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Value};
use uuid::Uuid;

use pen_core::db::conversations as db;
use pen_core::error::ApiError;
use pen_core::models::AuthUser;

use crate::state::AppState;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ListQuery {
    #[serde(default)]
    pub workspace_id: Option<Uuid>,
}

pub async fn list(
    State(state): State<AppState>,
    Extension(user): Extension<AuthUser>,
    Query(q): Query<ListQuery>,
) -> Result<Json<Value>, ApiError> {
    let list = db::list_for_user(&state.db().main, &user.id, q.workspace_id).await?;
    Ok(Json(json!({ "conversations": list })))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateBody {
    pub title: Option<String>,
    #[serde(default)]
    pub workspace_id: Option<Uuid>,
    #[serde(default)]
    pub metadata: Option<Value>,
}

pub async fn create(
    State(state): State<AppState>,
    Extension(user): Extension<AuthUser>,
    Json(body): Json<CreateBody>,
) -> Result<Json<Value>, ApiError> {
    let title = body
        .title
        .as_deref()
        .map(|t| pen_core::utils::sanitize_text(t, 255))
        .filter(|t| !t.is_empty())
        .unwrap_or_else(|| "Nouvelle conversation".to_string());
    let conv = db::create(
        &state.db().main,
        &user.id,
        body.workspace_id,
        &title,
        body.metadata.as_ref(),
    )
    .await?;
    Ok(Json(serde_json::to_value(conv)?))
}

async fn load_owned(
    state: &AppState,
    user: &AuthUser,
    id: Uuid,
) -> Result<pen_core::models::AIConversation, ApiError> {
    let conv = db::get(&state.db().main, id)
        .await?
        .ok_or_else(|| ApiError::not_found("CONVERSATION_NOT_FOUND", "Conversation introuvable"))?;
    if conv.user_id != user.id {
        return Err(ApiError::forbidden(
            "CONVERSATION_ACCESS_DENIED",
            "Accès refusé",
        ));
    }
    Ok(conv)
}

pub async fn get(
    State(state): State<AppState>,
    Extension(user): Extension<AuthUser>,
    Path(id): Path<Uuid>,
) -> Result<Json<Value>, ApiError> {
    let conv = load_owned(&state, &user, id).await?;
    Ok(Json(serde_json::to_value(conv)?))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateBody {
    pub title: Option<String>,
}

pub async fn update(
    State(state): State<AppState>,
    Extension(user): Extension<AuthUser>,
    Path(id): Path<Uuid>,
    Json(body): Json<UpdateBody>,
) -> Result<Json<Value>, ApiError> {
    load_owned(&state, &user, id).await?;
    let title = body
        .title
        .as_deref()
        .map(|t| pen_core::utils::sanitize_text(t, 255))
        .filter(|t| !t.is_empty())
        .ok_or_else(|| ApiError::bad_request("INVALID_TITLE", "Titre requis"))?;
    let conv = db::update_title(&state.db().main, id, &title).await?;
    Ok(Json(serde_json::to_value(conv)?))
}

pub async fn delete(
    State(state): State<AppState>,
    Extension(user): Extension<AuthUser>,
    Path(id): Path<Uuid>,
) -> Result<Json<Value>, ApiError> {
    load_owned(&state, &user, id).await?;
    db::soft_delete(&state.db().main, id).await?;
    Ok(Json(json!({ "success": true })))
}

pub async fn messages(
    State(state): State<AppState>,
    Extension(user): Extension<AuthUser>,
    Path(id): Path<Uuid>,
) -> Result<Json<Value>, ApiError> {
    load_owned(&state, &user, id).await?;
    let msgs = db::list_messages(&state.db().main, id, 500).await?;
    Ok(Json(json!({ "messages": msgs })))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AddMessageBody {
    pub role: String,
    pub content: String,
    #[serde(default)]
    pub mode: Option<String>,
    #[serde(default)]
    pub mentions: Option<Value>,
}

pub async fn add_message(
    State(state): State<AppState>,
    Extension(user): Extension<AuthUser>,
    Path(id): Path<Uuid>,
    Json(body): Json<AddMessageBody>,
) -> Result<Json<Value>, ApiError> {
    load_owned(&state, &user, id).await?;
    let role = match body.role.to_uppercase().as_str() {
        "USER" | "ASSISTANT" => body.role.to_uppercase(),
        _ => return Err(ApiError::bad_request("INVALID_ROLE", "Role invalide")),
    };
    let extra = db::MessageExtra {
        mentions: body.mentions.as_ref(),
        mode: body.mode.as_deref(),
        ..Default::default()
    };
    let msg = db::add_message(&state.db().main, id, &role, &body.content, &extra).await?;
    Ok(Json(serde_json::to_value(msg)?))
}

pub async fn generate_title(
    State(state): State<AppState>,
    Extension(user): Extension<AuthUser>,
    Path(id): Path<Uuid>,
) -> Result<Json<Value>, ApiError> {
    load_owned(&state, &user, id).await?;
    let msgs = db::list_messages(&state.db().main, id, 3).await?;
    let first_user = msgs
        .iter()
        .find(|m| m.role == "USER")
        .map(|m| m.content.chars().take(60).collect::<String>())
        .unwrap_or_else(|| "Conversation".to_string());
    let title = pen_core::utils::sanitize_text(&first_user, 60);
    let conv = db::update_title(&state.db().main, id, &title).await?;
    Ok(Json(serde_json::to_value(conv)?))
}
