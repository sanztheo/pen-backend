//! User routes (`/api/user/*`, `/api/auth/profile`).

use axum::extract::State;
use axum::extension::Extension;
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Value};

use pen_core::error::ApiError;
use pen_core::models::AuthUser;

use crate::state::AppState;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateProfileBody {
    pub first_name: Option<String>,
    pub last_name: Option<String>,
    pub avatar_url: Option<String>,
    pub settings: Option<Value>,
}

pub async fn profile(State(state): State<AppState>, Extension(user): Extension<AuthUser>) -> Result<Json<Value>, ApiError> {
    let row = pen_core::db::users::get_user(&state.db().main, &user.id)
        .await
        .map_err(ApiError::internal)?;
    match row {
        Some(u) => Ok(Json(serde_json::to_value(u)?)),
        None => Err(ApiError::not_found("USER_NOT_FOUND", "Utilisateur introuvable")),
    }
}

pub async fn update_profile(
    State(state): State<AppState>,
    Extension(user): Extension<AuthUser>,
    Json(body): Json<UpdateProfileBody>,
) -> Result<Json<Value>, ApiError> {
    let updated = pen_core::db::users::update_profile(
        &state.db().main,
        &user.id,
        body.first_name.as_deref(),
        body.last_name.as_deref(),
        body.avatar_url.as_deref(),
        body.settings.as_ref(),
    )
    .await
    .map_err(ApiError::internal)?;
    Ok(Json(serde_json::to_value(updated)?))
}

/// Autocompletion preference (`get/put /personalization`).
pub async fn get_personalization(
    State(state): State<AppState>,
    Extension(user): Extension<AuthUser>,
) -> Result<Json<Value>, ApiError> {
    let u = pen_core::db::users::get_user(&state.db().main, &user.id)
        .await
        .map_err(ApiError::internal)?
        .ok_or_else(|| ApiError::not_found("USER_NOT_FOUND", "Utilisateur introuvable"))?;
    Ok(Json(json!({
        "autocompletionEnabled": u.autocompletion_enabled,
        "onboardingCompleted": u.onboarding_completed,
        "language": user.language.unwrap_or_else(|| "fr".into()),
        "theme": user.theme.unwrap_or_else(|| "light".into()),
        "settings": u.settings,
    })))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PersonalizationBody {
    pub autocompletion_enabled: Option<bool>,
    pub language: Option<String>,
    pub theme: Option<String>,
    pub settings: Option<Value>,
}

pub async fn put_personalization(
    State(state): State<AppState>,
    Extension(user): Extension<AuthUser>,
    Json(body): Json<PersonalizationBody>,
) -> Result<Json<Value>, ApiError> {
    if let Some(enabled) = body.autocompletion_enabled {
        pen_core::db::users::set_autocompletion(&state.db().main, &user.id, enabled)
            .await
            .map_err(ApiError::internal)?;
    }
    if let Some(settings) = &body.settings {
        pen_core::db::users::update_profile(&state.db().main, &user.id, None, None, None, Some(settings))
            .await
            .map_err(ApiError::internal)?;
    }
    Ok(Json(json!({ "success": true })))
}

pub async fn complete_onboarding(
    State(state): State<AppState>,
    Extension(user): Extension<AuthUser>,
) -> Result<Json<Value>, ApiError> {
    pen_core::db::users::set_onboarding_completed(&state.db().main, &user.id, true)
        .await
        .map_err(ApiError::internal)?;
    Ok(Json(json!({ "success": true })))
}
