//! Billing: subscriptions, webhook idempotency, plan limits.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::FromRow;

#[derive(Debug, Clone, FromRow, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UserSubscription {
    pub id: uuid::Uuid,
    pub user_id: String,
    pub plan: String,
    pub status: String,
    pub clerk_subscription_id: Option<String>,
    pub paddle_customer_id: Option<String>,
    pub paddle_subscription_id: Option<String>,
    pub current_period_start: Option<DateTime<Utc>>,
    pub current_period_end: Option<DateTime<Utc>>,
    pub cancel_at_period_end: bool,
    pub canceled_at: Option<DateTime<Utc>>,
    pub trial_start: Option<DateTime<Utc>>,
    pub trial_end: Option<DateTime<Utc>>,
    pub metadata: Option<serde_json::Value>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

/// Webhook event idempotency guard (`webhook_events`).
#[derive(Debug, Clone, FromRow, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WebhookEvent {
    pub id: uuid::Uuid,
    pub event_id: String,
    #[serde(rename = "type")]
    pub event_type: String,
    pub processed_at: DateTime<Utc>,
}

/// Per-plan quotas — Rust port of `src/config/planLimits.ts`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlanLimits {
    pub ai_credits_limit: f64,
    pub workspaces_limit: i32,
    pub custom_quizzes_limit: i32,
    pub preset_sequences_limit: i32,
    pub pages_selection_limit: i32,
    pub questions_per_quiz_limit: i32,
    pub advanced_quizzes_limit: i32,
    pub custom_agents_limit: i32,
    pub daily_expensive_model_limit: i32,
}

pub const PLAN_LIMITS_FREE: PlanLimits = PlanLimits {
    ai_credits_limit: 50.0,
    workspaces_limit: 1,
    custom_quizzes_limit: 5,
    preset_sequences_limit: 1,
    pages_selection_limit: 2,
    questions_per_quiz_limit: 10,
    advanced_quizzes_limit: 10,
    custom_agents_limit: 1,
    daily_expensive_model_limit: 0,
};

pub const PLAN_LIMITS_PREMIUM: PlanLimits = PlanLimits {
    ai_credits_limit: 500.0,
    workspaces_limit: 1,
    custom_quizzes_limit: 20,
    preset_sequences_limit: -1,
    pages_selection_limit: 10,
    questions_per_quiz_limit: 20,
    advanced_quizzes_limit: -1,
    custom_agents_limit: 5,
    daily_expensive_model_limit: 0,
};

pub const PLAN_LIMITS_ULTRA: PlanLimits = PlanLimits {
    ai_credits_limit: 2000.0,
    workspaces_limit: 1,
    custom_quizzes_limit: -1,
    preset_sequences_limit: -1,
    pages_selection_limit: 30,
    questions_per_quiz_limit: 40,
    advanced_quizzes_limit: -1,
    custom_agents_limit: 20,
    daily_expensive_model_limit: 100,
};

pub fn plan_limits(plan: crate::config::SubscriptionPlan) -> PlanLimits {
    use crate::config::SubscriptionPlan::*;
    match plan {
        FreeUser => PLAN_LIMITS_FREE,
        Premium => PLAN_LIMITS_PREMIUM,
        Ultra => PLAN_LIMITS_ULTRA,
    }
}

/// Paddle webhook event envelope (subset used by Pennote).
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct PaddleEvent {
    #[serde(alias = "eventType", rename = "event_type")]
    pub event_type: String,
    #[serde(alias = "eventId", rename = "event_id")]
    pub event_id: String,
    pub data: serde_json::Value,
    #[serde(default)]
    pub occurred_at: Option<String>,
}
