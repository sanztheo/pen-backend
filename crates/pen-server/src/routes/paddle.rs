//! Paddle webhook — raw-body signature verification + subscription lifecycle.
//!
//! Port of `src/routes/paddleWebhooks.ts` + `paddleWebhookHelpers.ts`.
//! Registered BEFORE the global rate limit; raw body required for HMAC.

use axum::body::Bytes;
use axum::extract::State;
use axum::http::HeaderMap;
use axum::routing::post;
use axum::{Json, Router};
use serde_json::Value;

use pen_core::billing::{
    extract_clerk_user_id, extract_first_item, extract_string, verify_paddle_signature,
    SIGNATURE_TOLERANCE_SECONDS,
};
use pen_core::db::billing as db;
use pen_core::error::ApiError;

use crate::state::AppState;

pub fn router() -> Router<AppState> {
    Router::new().route("/paddle", post(handler))
}

pub async fn handler(
    State(state): State<AppState>,
    headers: HeaderMap,
    body: Bytes,
) -> Result<Json<Value>, ApiError> {
    tracing::info!("[WEBHOOK] Paddle route hit");

    let signature = headers
        .get("paddle-signature")
        .and_then(|v| v.to_str().ok())
        .ok_or_else(|| {
            ApiError::bad_request("MISSING_SIGNATURE", "Paddle-Signature header required")
        })?;

    verify_paddle_signature(
        &state.config().paddle.webhook_secret,
        signature,
        &body,
        chrono::Utc::now().timestamp(),
        SIGNATURE_TOLERANCE_SECONDS,
    )
    .map_err(|e| {
        tracing::warn!(error = %e, "[WEBHOOK] signature verification failed");
        ApiError::unauthorized("INVALID_SIGNATURE", "Signature Paddle invalide")
    })?;

    let payload: Value = serde_json::from_slice(&body)?;
    let event_type = payload
        .get("eventType")
        .or_else(|| payload.get("event_type"))
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let event_id = payload
        .get("eventId")
        .or_else(|| payload.get("event_id"))
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let data = payload.get("data").cloned().unwrap_or(Value::Null);

    tracing::info!(%event_type, %event_id, "[WEBHOOK] Paddle event");

    if !event_id.is_empty() {
        let fresh = db::record_webhook_event(&state.db().main, &event_id, &event_type).await?;
        if !fresh {
            tracing::info!(%event_id, "[WEBHOOK] event already processed — skipping");
            return Ok(Json(serde_json::json!({ "received": true, "duplicate": true })));
        }
    }

    let custom = extract_clerk_user_id(&data);
    let user_id = custom.as_deref();
    let paddle_customer_id = extract_string(&data, "customerId", "customer_id");
    let subscription_id = extract_string(&data, "id", "");

    match event_type.as_str() {
        "subscription.created" | "subscription.activated" => {
            let (price_id, product_id) = extract_first_item(&data).ok_or_else(|| {
                ApiError::bad_request(
                    "PADDLE_PAYLOAD_MISSING_ITEMS",
                    format!("eventId={event_id} type={event_type}"),
                )
            })?;
            let plan = state
                .config()
                .paddle
                .plan_from_product(&product_id);
            if plan == pen_core::config::SubscriptionPlan::FreeUser
                && !state.config().paddle.is_premium_price(&price_id)
            {
                return Err(ApiError::bad_request(
                    "PADDLE_UNKNOWN_PRODUCT_ID",
                    format!("eventId={event_id} productId={product_id}"),
                ));
            }
            let plan = if state.config().paddle.is_premium_price(&price_id)
                && plan == pen_core::config::SubscriptionPlan::FreeUser
            {
                pen_core::config::SubscriptionPlan::Premium
            } else {
                plan
            };

            let user_id = user_id.ok_or_else(|| {
                ApiError::bad_request(
                    "PADDLE_ACTIVATED_NO_USER",
                    format!("eventId={event_id} subscriptionId={}", subscription_id.as_deref().unwrap_or("?")),
                )
            })?;

            db::upsert_subscription(
                &state.db().main,
                user_id,
                plan.as_str(),
                "active",
                paddle_customer_id.as_deref(),
                subscription_id.as_deref(),
                parse_ts(&data, "currentPeriodStartedAt"),
                parse_ts(&data, "currentPeriodEndsAt"),
                Some(false),
                parse_ts(&data, "trialStartedAt"),
                parse_ts(&data, "trialEndsAt"),
            )
            .await?;
            db::apply_plan_limits(&state.db().main, user_id, plan.as_str()).await?;
            tracing::info!(%user_id, plan = plan.as_str(), "[WEBHOOK] subscription activated");
        }

        "subscription.updated" => {
            if let Some(sub_id) = subscription_id.as_deref() {
                if let Some(sub) = db::get_subscription_by_paddle_id(&state.db().main, sub_id).await? {
                    let plan = pen_core::config::SubscriptionPlan::parse(&sub.plan);
                    db::upsert_subscription(
                        &state.db().main,
                        &sub.user_id,
                        plan.as_str(),
                        "active",
                        paddle_customer_id.as_deref(),
                        Some(sub_id),
                        parse_ts(&data, "currentPeriodStartedAt"),
                        parse_ts(&data, "currentPeriodEndsAt"),
                        Some(sub.cancel_at_period_end),
                        None,
                        None,
                    )
                    .await?;
                }
            }
        }

        "subscription.canceled" => {
            if let Some(sub_id) = subscription_id.as_deref() {
                if let Some(sub) = db::get_subscription_by_paddle_id(&state.db().main, sub_id).await? {
                    db::set_cancel_at_period_end(&state.db().main, &sub.user_id, true).await?;
                    tracing::info!(user_id = %sub.user_id, "[WEBHOOK] subscription canceled");
                }
            }
        }

        "subscription.ended" | "subscription.past_due" | "subscription.paused" => {
            let status = match event_type.as_str() {
                "subscription.ended" => "ended",
                "subscription.past_due" => "past_due",
                _ => "incomplete",
            };
            if let Some(sub_id) = subscription_id.as_deref() {
                if let Some(sub) = db::get_subscription_by_paddle_id(&state.db().main, sub_id).await? {
                    db::set_status(&state.db().main, &sub.user_id, status).await?;
                }
            }
        }

        "subscription.resumed" => {
            if let Some(sub_id) = subscription_id.as_deref() {
                if let Some(sub) = db::get_subscription_by_paddle_id(&state.db().main, sub_id).await? {
                    db::set_status(&state.db().main, &sub.user_id, "active").await?;
                    db::set_cancel_at_period_end(&state.db().main, &sub.user_id, false).await?;
                }
            }
        }

        "transaction.completed" => {
            // Receipt: record usage only (plan changes flow through subscription.*).
            if let Some(user_id) = user_id {
                db::record_usage(
                    &state.db().main,
                    user_id,
                    "billing",
                    "transaction_completed",
                    1,
                    Some(&data),
                )
                .await?;
            }
        }

        _ => {
            tracing::debug!(%event_type, "[WEBHOOK] unhandled event type");
        }
    }

    Ok(Json(serde_json::json!({ "received": true })))
}

fn parse_ts(data: &Value, key: &str) -> Option<chrono::DateTime<chrono::Utc>> {
    data.get(key)
        .and_then(|v| v.as_str())
        .and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok())
        .map(|dt| dt.with_timezone(&chrono::Utc))
}
