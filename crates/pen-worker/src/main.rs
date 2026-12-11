//! pen-worker — dedicated background runner (Rust rewrite of the BullMQ
//! workers in `src/workers/*` and the crons in `src/cron/*`).
//!
//! The server already runs a lightweight in-process job loop (parity with the
//! single-replica Express deployment). This binary is the *dedicated* worker
//! for setups that want jobs isolated from the HTTP process: it consumes the
//! same Redis queues and runs the heavier scheduled tasks.

use std::time::Duration;

use pen_core::config::Config;
use pen_core::db::Db;
use pen_core::redis::RedisStore;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "info".into()),
        )
        .with_target(false)
        .init();

    let config = Config::from_env()?;
    tracing::info!("[BOOT] pen-worker starting");

    let db = Db::connect(&config.database_url, &config.embedding_database_url).await?;
    let redis = RedisStore::connect(&config.redis_url).await?;

    // Retry-with-backoff on the initial connection (boot parity).
    if !db.test_connection_with_retry(3).await {
        anyhow::bail!("[BOOT] database unreachable after retries");
    }

    let mut tick = tokio::time::interval(Duration::from_secs(15));
    let mut hourly = tokio::time::interval(Duration::from_secs(3600));

    loop {
        tokio::select! {
            _ = tick.tick() => {
                let now = chrono::Utc::now().timestamp();
                if let Err(e) = redis.promote_delayed("jobs", now).await {
                    tracing::debug!(error = %e, "[WORKER] promote_delayed failed");
                }
                while let Ok(Some(job)) = redis.dequeue("jobs", 0.5).await {
                    if let Err(e) = run_job(&db, &redis, job).await {
                        tracing::error!(error = %e, "[WORKER] job failed");
                    }
                }
            }
            _ = hourly.tick() => {
                if let Err(e) = monthly_reset(&db).await {
                    tracing::error!(error = %e, "[WORKER] monthly reset failed");
                }
                if let Err(e) = purge_trash_all(&db).await {
                    tracing::error!(error = %e, "[WORKER] trash purge failed");
                }
            }
            _ = tokio::signal::ctrl_c() => {
                tracing::info!("🛑 [WORKER] shutdown");
                break;
            }
        }
    }
    Ok(())
}

async fn run_job(db: &Db, redis: &RedisStore, job: serde_json::Value) -> anyhow::Result<()> {
    let kind = job["kind"].as_str().unwrap_or("");
    let job_id = job["id"].as_str().unwrap_or("");
    tracing::info!(%kind, %job_id, "[WORKER] running");
    match kind {
        "purge_trash" => {
            let workspace_id: uuid::Uuid = serde_json::from_value(job["workspaceId"].clone())?;
            pen_core::db::pages::purge_expired_trash(&db.main, workspace_id).await?;
        }
        "monthly_reset" => monthly_reset(db).await?,
        "embed_page" => {
            let page_id = job["pageId"].clone();
            tracing::info!(%page_id, "[WORKER] embedding job (RAG port pending)");
        }
        other => tracing::warn!(kind = other, "[WORKER] unknown job kind"),
    }
    if !job_id.is_empty() {
        let _ = redis
            .set_json(
                &format!("job:result:{job_id}"),
                &serde_json::json!({ "done": true }),
                Some(3600),
            )
            .await;
    }
    Ok(())
}

/// Monthly quota reset (port of `lib/monthlyReset.ts`).
async fn monthly_reset(db: &Db) -> anyhow::Result<()> {
    let rows = sqlx::query(
        "UPDATE user_limits SET ai_credits_used = 0, custom_quizzes_used = 0, \
         preset_sequences_used = 0, advanced_quizzes_used = 0, last_reset_at = now() \
         WHERE reset_type = 'monthly' AND last_reset_at < now() - interval '30 days'",
    )
    .execute(&db.main)
    .await?
    .rows_affected();
    if rows > 0 {
        tracing::info!(count = rows, "[WORKER] monthly limits reset");
    }
    Ok(())
}

/// GDPR trash purge across all workspaces (port of `emptyTrashJob.ts`).
async fn purge_trash_all(db: &Db) -> anyhow::Result<()> {
    let workspaces: Vec<uuid::Uuid> =
        sqlx::query_scalar("SELECT id FROM workspaces WHERE is_archived = false")
            .fetch_all(&db.main)
            .await?;
    for ws in workspaces {
        let audit = pen_core::db::pages::purge_expired_trash(&db.main, ws).await?;
        if audit.total_count > 0 {
            tracing::info!(workspace = %ws, purged = audit.total_count, "[WORKER] trash purged");
        }
    }
    Ok(())
}
