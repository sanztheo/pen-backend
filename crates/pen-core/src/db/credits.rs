//! AI credit accounting — atomic UPSERT deduction + audit trail.
//!
//! Direct port of `src/services/credits/aiCreditsService.ts` (PRE-MORTEM #6:
//! deduct, corrective refund and audit log share one transaction).

use anyhow::Result;
use sqlx::PgPool;

pub struct DeductionOutcome {
    pub success: bool,
    pub remaining_credits: f64,
    pub limit_reached: bool,
    pub message: String,
}

/// Deduct `amount` credits for `user_id`, auditing every movement.
pub async fn deduct_credits(
    pool: &PgPool,
    user_id: &str,
    amount: f64,
    action: Option<&str>,
) -> Result<DeductionOutcome> {
    let action = action.unwrap_or("ai_action");
    let mut tx = pool.begin().await?;

    // Atomic UPSERT keeps concurrent deductions deadlock-free.
    let row = sqlx::query_as::<_, (f64, f64)>(
        r#"
        INSERT INTO user_limits (
            user_id, ai_credits_used, ai_credits_limit,
            workspaces_used, workspaces_limit, projects_used, projects_limit,
            custom_quizzes_used, custom_quizzes_limit, preset_sequences_used, preset_sequences_limit,
            last_reset_at, reset_type, created_at, updated_at, pages_limit, pages_used
        )
        VALUES ($1, $2, 50, 0, 2, 0, 4, 0, 5, 0, 1, now(), 'monthly', now(), now(), -1, 0)
        ON CONFLICT (user_id)
        DO UPDATE SET
            ai_credits_used = user_limits.ai_credits_used + $2,
            updated_at = now()
        RETURNING ai_credits_used, ai_credits_limit
        "#,
    )
    .bind(user_id)
    .bind(amount)
    .fetch_one(&mut *tx)
    .await?;

    let (ai_credits_used, ai_credits_limit) = row;
    let succeeded = ai_credits_limit < 0.0 || ai_credits_used <= ai_credits_limit;

    if !succeeded {
        // Same-transaction corrective refund.
        sqlx::query(
            r#"UPDATE user_limits
               SET ai_credits_used = GREATEST(0, ai_credits_used - $2), updated_at = now()
               WHERE user_id = $1"#,
        )
        .bind(user_id)
        .bind(amount)
        .execute(&mut *tx)
        .await?;

        let refunded_usage = (ai_credits_used - amount).max(0.0);
        let remaining = if ai_credits_limit < 0.0 {
            -1.0
        } else {
            (ai_credits_limit - refunded_usage).max(0.0)
        };

        sqlx::query(
            r#"INSERT INTO credit_transactions (id, user_id, type, amount, action, reason, created_at)
               VALUES ($1, $2, 'refund', $3, $4, 'over_quota_auto_refund', now())"#,
        )
        .bind(uuid::Uuid::new_v4().to_string())
        .bind(user_id)
        .bind(amount)
        .bind(action)
        .execute(&mut *tx)
        .await?;

        tx.commit().await?;
        return Ok(DeductionOutcome {
            success: false,
            remaining_credits: remaining,
            limit_reached: true,
            message: "Limite de crédits IA atteinte".into(),
        });
    }

    let remaining = if ai_credits_limit < 0.0 {
        -1.0
    } else {
        (ai_credits_limit - ai_credits_used).max(0.0)
    };

    sqlx::query(
        r#"INSERT INTO credit_transactions (id, user_id, type, amount, action, created_at)
           VALUES ($1, $2, 'deduct', $3, $4, now())"#,
    )
    .bind(uuid::Uuid::new_v4().to_string())
    .bind(user_id)
    .bind(amount)
    .bind(action)
    .execute(&mut *tx)
    .await?;

    tx.commit().await?;
    Ok(DeductionOutcome {
        success: true,
        remaining_credits: remaining,
        limit_reached: false,
        message: "Crédits déduits".into(),
    })
}

/// Refund credits (failed generation, admin gesture…). Audited.
pub async fn refund_credits(
    pool: &PgPool,
    user_id: &str,
    amount: f64,
    action: Option<&str>,
    reason: Option<&str>,
) -> Result<f64> {
    let mut tx = pool.begin().await?;
    sqlx::query(
        r#"UPDATE user_limits
           SET ai_credits_used = GREATEST(0, ai_credits_used - $2), updated_at = now()
           WHERE user_id = $1"#,
    )
    .bind(user_id)
    .bind(amount)
    .execute(&mut *tx)
    .await?;
    sqlx::query(
        r#"INSERT INTO credit_transactions (id, user_id, type, amount, action, reason, created_at)
           VALUES ($1, $2, 'refund', $3, $4, $5, now())"#,
    )
    .bind(uuid::Uuid::new_v4().to_string())
    .bind(user_id)
    .bind(amount)
    .bind(action.unwrap_or("ai_action"))
    .bind(reason.unwrap_or("manual_refund"))
    .execute(&mut *tx)
    .await?;
    let remaining = sqlx::query_scalar::<_, f64>(
        r#"SELECT CASE WHEN ai_credits_limit < 0 THEN -1
                       ELSE GREATEST(0, ai_credits_limit - ai_credits_used) END
           FROM user_limits WHERE user_id = $1"#,
    )
    .bind(user_id)
    .fetch_one(&mut *tx)
    .await
    .unwrap_or(-1.0);
    tx.commit().await?;
    Ok(remaining)
}

pub async fn remaining_credits(pool: &PgPool, user_id: &str) -> Result<f64> {
    let remaining = sqlx::query_scalar::<_, f64>(
        r#"SELECT CASE WHEN ai_credits_limit < 0 THEN -1
                       ELSE GREATEST(0, ai_credits_limit - ai_credits_used) END
           FROM user_limits WHERE user_id = $1"#,
    )
    .bind(user_id)
    .fetch_optional(pool)
    .await?
    .unwrap_or(0.0);
    Ok(remaining)
}

pub async fn list_transactions(
    pool: &PgPool,
    user_id: &str,
    limit: i64,
) -> Result<Vec<crate::models::CreditTransaction>> {
    let rows = sqlx::query_as::<_, crate::models::CreditTransaction>(
        r#"SELECT id, user_id, type AS tx_type, amount, action, reason, correlation_id, created_at
           FROM credit_transactions WHERE user_id = $1 ORDER BY created_at DESC LIMIT $2"#,
    )
    .bind(user_id)
    .bind(limit)
    .fetch_all(pool)
    .await?;
    Ok(rows)
}
