//! Billing routes (`/api/billing/*`). Paddle checkout/portal via REST API.

use axum::extract::State;
use axum::extension::Extension;
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Value};

use pen_core::config::SubscriptionPlan;
use pen_core::db::billing as db;
use pen_core::error::ApiError;
use pen_core::models::{plan_limits, AuthUser};

use crate::middleware::ImpersonatedBy;
use crate::state::AppState;

pub async fn subscription(
    State(state): State<AppState>,
    Extension(user): Extension<AuthUser>,
) -> Result<Json<Value>, ApiError> {
    let sub = db::get_subscription_by_user(&state.db().main, &user.id).await?;
    let plan = sub
        .as_ref()
        .map(|s| SubscriptionPlan::parse(&s.plan))
        .unwrap_or(SubscriptionPlan::FreeUser);
    Ok(Json(json!({
        "subscription": sub,
        "plan": plan.as_str(),
        "limits": plan_limits(plan),
    })))
}

pub async fn stats(
    State(state): State<AppState>,
    Extension(user): Extension<AuthUser>,
) -> Result<Json<Value>, ApiError> {
    let limits = pen_core::db::users::get_or_create_limits(&state.db().main, &user.id).await?;
    Ok(Json(json!({
        "aiCreditsUsed": limits.ai_credits_used,
        "aiCreditsLimit": limits.ai_credits_limit,
        "aiCreditsRemaining": limits.remaining_ai_credits(),
    })))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CheckoutBody {
    pub price_id: String,
    #[serde(default)]
    pub success_url: Option<String>,
    #[serde(default)]
    pub cancel_url: Option<String>,
}

/// Paddle checkout session (transaction.create with checkout settings).
pub async fn checkout_session(
    State(state): State<AppState>,
    Extension(user): Extension<AuthUser>,
    Json(body): Json<CheckoutBody>,
) -> Result<Json<Value>, ApiError> {
    let cfg = state.config();
    if !cfg.paddle.is_premium_price(&body.price_id) && !cfg.paddle.is_ultra_price(&body.price_id) {
        return Err(ApiError::bad_request("INVALID_PRICE", "Price ID inconnu"));
    }

    let resp = state
        .inner
        .http
        .post("https://api.paddle.com/transactions")
        .bearer_auth(&cfg.paddle.api_key)
        .json(&json!({
            "items": [{"priceId": body.price_id, "quantity": 1}],
            "customData": {"clerkUserId": user.id},
            "checkout": {
                "url": body.success_url,
            }
        }))
        .send()
        .await
        .map_err(ApiError::internal)?;

    if !resp.status().is_success() {
        let status = resp.status();
        let text = resp.text().await.unwrap_or_default();
        tracing::error!(%status, body = %text, "[BILLING] Paddle checkout failed");
        return Err(ApiError::internal(anyhow::anyhow!(
            "Paddle checkout error ({status})"
        )));
    }
    let body: Value = resp.json().await.map_err(ApiError::internal)?;
    Ok(Json(json!({
        "checkoutUrl": body["data"]["checkout"]["url"],
        "transactionId": body["data"]["id"],
    })))
}

pub async fn portal_url(
    State(state): State<AppState>,
    Extension(user): Extension<AuthUser>,
) -> Result<Json<Value>, ApiError> {
    let sub = db::get_subscription_by_user(&state.db().main, &user.id).await?;
    let customer_id = sub
        .and_then(|s| s.paddle_customer_id)
        .ok_or_else(|| ApiError::not_found("NO_PADDLE_CUSTOMER", "Aucun abonnement Paddle"))?;

    let resp = state
        .inner
        .http
        .post("https://api.paddle.com/customers/login")
        .bearer_auth(&state.config().paddle.api_key)
        .json(&json!({ "customerId": customer_id }))
        .send()
        .await
        .map_err(ApiError::internal)?;
    let body: Value = resp.json().await.map_err(ApiError::internal)?;
    Ok(Json(json!({ "portalUrl": body["data"]["url"] })))
}

pub async fn cancel(
    State(state): State<AppState>,
    Extension(user): Extension<AuthUser>,
    impersonation: Option<Extension<ImpersonatedBy>>,
) -> Result<Json<Value>, ApiError> {
    if impersonation.is_some() {
        return Err(ApiError::forbidden(
            "IMPERSONATION_BLOCKED",
            "This action is not allowed during impersonation",
        ));
    }
    let sub = db::get_subscription_by_user(&state.db().main, &user.id)
        .await?
        .ok_or_else(|| ApiError::not_found("NO_SUBSCRIPTION", "Aucun abonnement"))?;
    let paddle_id = sub
        .paddle_subscription_id
        .ok_or_else(|| ApiError::bad_request("NO_PADDLE_SUB", "Abonnement non lié à Paddle"))?;

    let resp = state
        .inner
        .http
        .post(format!(
            "https://api.paddle.com/subscriptions/{paddle_id}/cancel"
        ))
        .bearer_auth(&state.config().paddle.api_key)
        .json(&json!({ "effectiveFrom": "next_billing_period" }))
        .send()
        .await
        .map_err(ApiError::internal)?;
    if !resp.status().is_success() {
        return Err(ApiError::internal(anyhow::anyhow!("Paddle cancel failed")));
    }
    let updated = db::set_cancel_at_period_end(&state.db().main, &user.id, true).await?;
    Ok(Json(serde_json::to_value(updated)?))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChangePlanBody {
    pub price_id: String,
}

/// Plan change via Paddle subscription update (proration billed by Paddle).
pub async fn change_plan(
    State(state): State<AppState>,
    Extension(user): Extension<AuthUser>,
    impersonation: Option<Extension<ImpersonatedBy>>,
    Json(body): Json<ChangePlanBody>,
) -> Result<Json<Value>, ApiError> {
    if impersonation.is_some() {
        return Err(ApiError::forbidden(
            "IMPERSONATION_BLOCKED",
            "This action is not allowed during impersonation",
        ));
    }
    let sub = db::get_subscription_by_user(&state.db().main, &user.id)
        .await?
        .ok_or_else(|| ApiError::not_found("NO_SUBSCRIPTION", "Aucun abonnement"))?;
    let paddle_id = sub
        .paddle_subscription_id
        .ok_or_else(|| ApiError::bad_request("NO_PADDLE_SUB", "Abonnement non lié à Paddle"))?;

    let resp = state
        .inner
        .http
        .patch(format!(
            "https://api.paddle.com/subscriptions/{paddle_id}"
        ))
        .bearer_auth(&state.config().paddle.api_key)
        .json(&json!({
            "prorationBillingMode": "prorated_immediately",
            "items": [{"priceId": body.price_id, "quantity": 1}]
        }))
        .send()
        .await
        .map_err(ApiError::internal)?;
    if !resp.status().is_success() {
        return Err(ApiError::internal(anyhow::anyhow!("Paddle change-plan failed")));
    }
    let plan = if state.config().paddle.is_ultra_price(&body.price_id) {
        SubscriptionPlan::Ultra
    } else {
        SubscriptionPlan::Premium
    };
    db::apply_plan_limits(&state.db().main, &user.id, plan.as_str()).await?;
    Ok(Json(json!({ "success": true, "plan": plan.as_str() })))
}

pub async fn prices(State(state): State<AppState>) -> Json<Value> {
    let cfg = state.config();
    Json(json!({
        "premium": {
            "monthly": cfg.paddle.price_premium_monthly,
            "yearly": cfg.paddle.price_premium_yearly,
        },
        "ultra": {
            "monthly": cfg.paddle.price_ultra_monthly,
            "yearly": cfg.paddle.price_ultra_yearly,
        },
        "trial": { "enabled": cfg.paddle.trial_enabled, "durationDays": cfg.paddle.trial_duration_days },
    }))
}
