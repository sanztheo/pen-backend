//! Agent marketplace routes (`/api/agents/*`).

use axum::extract::{Path, State};
use axum::extension::Extension;
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Value};
use uuid::Uuid;

use pen_core::db::agents as db;
use pen_core::error::ApiError;
use pen_core::models::AuthUser;

use crate::state::AppState;

/// GET /api/agents/presets — built-in agents (port of `services/agent` presets).
pub async fn presets() -> Json<Value> {
    Json(json!({
        "agents": [
            {
                "id": "pennote",
                "name": "Pennote",
                "emoji": "🧠",
                "description": "Assistant général Pennote — recherche, création de pages, quiz.",
                "default": true,
            },
            {
                "id": "quiz-master",
                "name": "Quiz Master",
                "emoji": "📝",
                "description": "Génère et corrige des quiz à partir de vos pages.",
            },
            {
                "id": "research",
                "name": "Research",
                "emoji": "🔍",
                "description": "Recherche web + sources, synthèses structurées.",
            },
        ]
    }))
}

pub async fn list_custom(
    State(state): State<AppState>,
    Extension(user): Extension<AuthUser>,
) -> Result<Json<Value>, ApiError> {
    let agents = db::list_custom(&state.db().main, &user.id).await?;
    Ok(Json(json!({ "agents": agents })))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateAgentBody {
    pub name: String,
    pub emoji: String,
    pub description: String,
    pub system_prompt: String,
}

pub async fn create_custom(
    State(state): State<AppState>,
    Extension(user): Extension<AuthUser>,
    Json(body): Json<CreateAgentBody>,
) -> Result<Json<Value>, ApiError> {
    // Quota: customAgentsLimit per plan.
    let limits = pen_core::db::users::get_or_create_limits(&state.db().main, &user.id)
        .await
        .map_err(ApiError::internal)?;
    let existing = db::list_custom(&state.db().main, &user.id).await?;
    let plan = pen_core::db::billing::get_subscription_by_user(&state.db().main, &user.id)
        .await?
        .map(|s| pen_core::config::SubscriptionPlan::parse(&s.plan))
        .unwrap_or(pen_core::config::SubscriptionPlan::FreeUser);
    let max_agents = pen_core::models::plan_limits(plan).custom_agents_limit.max(0) as usize;
    if existing.len() >= max_agents {
        return Err(ApiError::forbidden(
            "AGENT_LIMIT_REACHED",
            "Limite d'agents personnalisés atteinte",
        ));
    }
    let _ = limits;

    let name = pen_core::utils::sanitize_text(&body.name, 50);
    let description = pen_core::utils::sanitize_text(&body.description, 200);
    if name.is_empty() || body.system_prompt.trim().is_empty() {
        return Err(ApiError::bad_request("INVALID_AGENT", "Champs agent invalides"));
    }
    let agent = db::create_custom(
        &state.db().main,
        &user.id,
        &name,
        &pen_core::utils::sanitize_text(&body.emoji, 10),
        &description,
        &body.system_prompt,
    )
    .await?;
    Ok(Json(serde_json::to_value(agent)?))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateAgentBody {
    pub name: Option<String>,
    pub emoji: Option<String>,
    pub description: Option<String>,
    pub system_prompt: Option<String>,
}

async fn load_owned(state: &AppState, user: &AuthUser, id: Uuid) -> Result<(), ApiError> {
    let agent = db::get_custom(&state.db().main, id)
        .await?
        .ok_or_else(|| ApiError::not_found("AGENT_NOT_FOUND", "Agent introuvable"))?;
    if agent.user_id != user.id {
        return Err(ApiError::forbidden("AGENT_ACCESS_DENIED", "Accès refusé"));
    }
    Ok(())
}

pub async fn update_custom(
    State(state): State<AppState>,
    Extension(user): Extension<AuthUser>,
    Path(id): Path<Uuid>,
    Json(body): Json<UpdateAgentBody>,
) -> Result<Json<Value>, ApiError> {
    load_owned(&state, &user, id).await?;
    let agent = db::update_custom(
        &state.db().main,
        id,
        body.name.as_deref(),
        body.emoji.as_deref(),
        body.description.as_deref(),
        body.system_prompt.as_deref(),
    )
    .await?;
    Ok(Json(serde_json::to_value(agent)?))
}

pub async fn delete_custom(
    State(state): State<AppState>,
    Extension(user): Extension<AuthUser>,
    Path(id): Path<Uuid>,
) -> Result<Json<Value>, ApiError> {
    load_owned(&state, &user, id).await?;
    db::deactivate_custom(&state.db().main, id).await?;
    Ok(Json(json!({ "success": true })))
}

pub async fn favorites(
    State(state): State<AppState>,
    Extension(user): Extension<AuthUser>,
) -> Result<Json<Value>, ApiError> {
    let favs = db::list_favorites(&state.db().main, &user.id).await?;
    Ok(Json(json!({ "favorites": favs })))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FavoriteBody {
    pub agent_id: String,
    pub agent_type: Option<String>,
}

pub async fn add_favorite(
    State(state): State<AppState>,
    Extension(user): Extension<AuthUser>,
    Json(body): Json<FavoriteBody>,
) -> Result<Json<Value>, ApiError> {
    let fav = db::add_favorite(
        &state.db().main,
        &user.id,
        &body.agent_id,
        body.agent_type.as_deref().unwrap_or("preset"),
    )
    .await?;
    Ok(Json(serde_json::to_value(fav)?))
}

pub async fn remove_favorite(
    State(state): State<AppState>,
    Extension(user): Extension<AuthUser>,
    Path(agent_id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    db::remove_favorite(&state.db().main, &user.id, &agent_id).await?;
    Ok(Json(json!({ "success": true })))
}
