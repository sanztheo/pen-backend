//! Billing persistence — subscriptions, webhook idempotency, usage records.

use anyhow::Result;
use sqlx::PgPool;

use crate::models::{UserSubscription, WebhookEvent};

const SUB_COLUMNS: &str = "id, user_id, plan::text AS plan, status::text AS status, clerk_subscription_id, paddle_customer_id, paddle_subscription_id, current_period_start, current_period_end, cancel_at_period_end, canceled_at, trial_start, trial_end, metadata, created_at, updated_at";

/// Register an event id as processed. Returns `false` when the event was
/// already recorded (genuine Paddle retries must not double-process).
pub async fn record_webhook_event(
    pool: &PgPool,
    event_id: &str,
    event_type: &str,
) -> Result<bool> {
    let inserted = sqlx::query_scalar::<_, bool>(
        r#"
        INSERT INTO webhook_events (id, event_id, type, processed_at)
        VALUES (gen_random_uuid(), $1, $2, now())
        ON CONFLICT (event_id) DO NOTHING
        RETURNING true
        "#,
    )
    .bind(event_id)
    .bind(event_type)
    .fetch_optional(pool)
    .await?;
    Ok(inserted.unwrap_or(false))
}

pub async fn get_subscription_by_user(pool: &PgPool, user_id: &str) -> Result<Option<UserSubscription>> {
    let sub = sqlx::query_as::<_, UserSubscription>(&format!(
        "SELECT {SUB_COLUMNS} FROM user_subscriptions WHERE user_id = $1"
    ))
    .bind(user_id)
    .fetch_optional(pool)
    .await?;
    Ok(sub)
}

pub async fn get_subscription_by_paddle_id(
    pool: &PgPool,
    paddle_subscription_id: &str,
) -> Result<Option<UserSubscription>> {
    let sub = sqlx::query_as::<_, UserSubscription>(&format!(
        "SELECT {SUB_COLUMNS} FROM user_subscriptions WHERE paddle_subscription_id = $1"
    ))
    .bind(paddle_subscription_id)
    .fetch_optional(pool)
    .await?;
    Ok(sub)
}

#[allow(clippy::too_many_arguments)]
pub async fn upsert_subscription(
    pool: &PgPool,
    user_id: &str,
    plan: &str,
    status: &str,
    paddle_customer_id: Option<&str>,
    paddle_subscription_id: Option<&str>,
    current_period_start: Option<chrono::DateTime<chrono::Utc>>,
    current_period_end: Option<chrono::DateTime<chrono::Utc>>,
    cancel_at_period_end: Option<bool>,
    trial_start: Option<chrono::DateTime<chrono::Utc>>,
    trial_end: Option<chrono::DateTime<chrono::Utc>>,
) -> Result<UserSubscription> {
    let sub = sqlx::query_as::<_, UserSubscription>(&format!(
        r#"
        INSERT INTO user_subscriptions (
            id, user_id, plan, status, paddle_customer_id, paddle_subscription_id,
            current_period_start, current_period_end, cancel_at_period_end,
            trial_start, trial_end, metadata, created_at, updated_at
        )
        VALUES (gen_random_uuid(), $1, $2::text::"SubscriptionPlan", $3::text::"SubscriptionStatus", $4, $5, $6, $7, COALESCE($8, false), $9, $10, '{{}}', now(), now())
        ON CONFLICT (user_id) DO UPDATE SET
            plan = EXCLUDED.plan::text::"SubscriptionPlan",
            status = EXCLUDED.status,
            paddle_customer_id = COALESCE(EXCLUDED.paddle_customer_id, user_subscriptions.paddle_customer_id),
            paddle_subscription_id = COALESCE(EXCLUDED.paddle_subscription_id, user_subscriptions.paddle_subscription_id),
            current_period_start = COALESCE(EXCLUDED.current_period_start, user_subscriptions.current_period_start),
            current_period_end = COALESCE(EXCLUDED.current_period_end, user_subscriptions.current_period_end),
            cancel_at_period_end = COALESCE(EXCLUDED.cancel_at_period_end, user_subscriptions.cancel_at_period_end),
            trial_start = COALESCE(EXCLUDED.trial_start, user_subscriptions.trial_start),
            trial_end = COALESCE(EXCLUDED.trial_end, user_subscriptions.trial_end),
            updated_at = now()
        RETURNING {SUB_COLUMNS}
        "#
    ))
    .bind(user_id)
    .bind(plan)
    .bind(status)
    .bind(paddle_customer_id)
    .bind(paddle_subscription_id)
    .bind(current_period_start)
    .bind(current_period_end)
    .bind(cancel_at_period_end)
    .bind(trial_start)
    .bind(trial_end)
    .fetch_one(pool)
    .await?;
    Ok(sub)
}

pub async fn set_status(pool: &PgPool, user_id: &str, status: &str) -> Result<UserSubscription> {
    let sub = sqlx::query_as::<_, UserSubscription>(&format!(
        r#"UPDATE user_subscriptions SET status = $2::text::"SubscriptionStatus", updated_at = now() WHERE user_id = $1 RETURNING {SUB_COLUMNS}"#
    ))
    .bind(user_id)
    .bind(status)
    .fetch_one(pool)
    .await?;
    Ok(sub)
}

pub async fn set_cancel_at_period_end(
    pool: &PgPool,
    user_id: &str,
    cancel: bool,
) -> Result<UserSubscription> {
    let sub = sqlx::query_as::<_, UserSubscription>(&format!(
        r#"UPDATE user_subscriptions
           SET cancel_at_period_end = $2, canceled_at = CASE WHEN $2 THEN now() ELSE NULL END, updated_at = now()
           WHERE user_id = $1 RETURNING {SUB_COLUMNS}"#
    ))
    .bind(user_id)
    .bind(cancel)
    .fetch_one(pool)
    .await?;
    Ok(sub)
}

/// Plan enforcement happens against `user_limits`; sync the credits limit when
/// the plan changes (see `sync-limits.ts`).
pub async fn apply_plan_limits(pool: &PgPool, user_id: &str, plan: &str) -> Result<()> {
    let limits = crate::models::plan_limits(crate::config::SubscriptionPlan::parse(plan));
    sqlx::query(
        r#"
        INSERT INTO user_limits (user_id, ai_credits_limit, custom_quizzes_limit, preset_sequences_limit,
                                 pages_selection_limit, questions_per_quiz_limit, advanced_quizzes_limit,
                                 created_at, updated_at)
        VALUES ($1, $2, $3, $4, $5, $6, $7, now(), now())
        ON CONFLICT (user_id) DO UPDATE SET
            ai_credits_limit = EXCLUDED.ai_credits_limit,
            custom_quizzes_limit = EXCLUDED.custom_quizzes_limit,
            preset_sequences_limit = EXCLUDED.preset_sequences_limit,
            pages_selection_limit = EXCLUDED.pages_selection_limit,
            questions_per_quiz_limit = EXCLUDED.questions_per_quiz_limit,
            advanced_quizzes_limit = EXCLUDED.advanced_quizzes_limit,
            updated_at = now()
        "#,
    )
    .bind(user_id)
    .bind(limits.ai_credits_limit)
    .bind(limits.custom_quizzes_limit)
    .bind(limits.preset_sequences_limit)
    .bind(limits.pages_selection_limit)
    .bind(limits.questions_per_quiz_limit)
    .bind(limits.advanced_quizzes_limit)
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn record_usage(
    pool: &PgPool,
    user_id: &str,
    resource_type: &str,
    action: &str,
    quantity: i32,
    metadata: Option<&serde_json::Value>,
) -> Result<()> {
    sqlx::query(
        r#"INSERT INTO usage_records (id, user_id, resource_type, action, quantity, metadata, created_at)
           VALUES (gen_random_uuid(), $1, $2, $3, $4, $5, now())"#,
    )
    .bind(user_id)
    .bind(resource_type)
    .bind(action)
    .bind(quantity)
    .bind(metadata)
    .execute(pool)
    .await?;
    Ok(())
}

/// Recent webhook events (admin diagnostics).
pub async fn recent_webhook_events(pool: &PgPool, limit: i64) -> Result<Vec<WebhookEvent>> {
    let events = sqlx::query_as::<_, WebhookEvent>(
        "SELECT id, event_id, type AS event_type, processed_at FROM webhook_events ORDER BY processed_at DESC LIMIT $1",
    )
    .bind(limit)
    .fetch_all(pool)
    .await?;
    Ok(events)
}
