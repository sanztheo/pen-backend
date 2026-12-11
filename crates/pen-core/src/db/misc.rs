//! Miscellaneous persistence helpers (product updates, admin aggregates).

use anyhow::Result;
use serde_json::json;
use sqlx::PgPool;

/// Published product updates (changelog modal).
pub async fn list_updates(pool: &PgPool) -> Result<Vec<serde_json::Value>> {
    let rows: Vec<(String, String, chrono::DateTime<chrono::Utc>, String, bool)> = sqlx::query_as(
        "SELECT id::text AS id, title, date, content, is_published FROM updates WHERE is_published = true ORDER BY date DESC LIMIT 50",
    )
    .fetch_all(pool)
    .await?;
    Ok(rows
        .into_iter()
        .map(|(id, title, date, content, published)| {
            json!({
                "id": id,
                "title": title,
                "date": date,
                "content": content,
                "isPublished": published,
            })
        })
        .collect())
}

/// High-level dashboard counters (port of `AdminDashboardController`).
pub async fn admin_dashboard_stats(pool: &PgPool) -> Result<serde_json::Value> {
    let (total_users, active_subs, quizzes_taken): (i64, i64, i64) = sqlx::query_as(
        r#"
        SELECT
            (SELECT COUNT(*) FROM users),
            (SELECT COUNT(*) FROM user_subscriptions WHERE plan <> 'free_user' AND status = 'active'),
            (SELECT COUNT(*) FROM quizzes)
        "#,
    )
    .fetch_one(pool)
    .await?;
    let credits_used: f64 = sqlx::query_scalar("SELECT COALESCE(SUM(ai_credits_used), 0) FROM user_limits")
        .fetch_one(pool)
        .await?;
    Ok(json!({
        "totalUsers": total_users,
        "activeSubscriptions": active_subs,
        "quizzesTaken": quizzes_taken,
        "aiCreditsUsed": credits_used,
    }))
}

/// Simple per-day signup counts for the admin trends chart.
pub async fn admin_signup_trends(pool: &PgPool, days: i32) -> Result<Vec<serde_json::Value>> {
    let rows: Vec<(chrono::NaiveDate, i64)> = sqlx::query_as(
        r#"
        SELECT date_trunc('day', created_at)::date AS day, COUNT(*) AS signups
        FROM users
        WHERE created_at > now() - ($1 || ' days')::interval
        GROUP BY 1 ORDER BY 1
        "#,
    )
    .bind(days.to_string())
    .fetch_all(pool)
    .await?;
    Ok(rows
        .into_iter()
        .map(|(day, count)| json!({ "day": day, "signups": count }))
        .collect())
}
