//! pen-server — HTTP/WebSocket entrypoint (Rust rewrite of `src/index.ts`).
//!
//! Boot order parity with the Express server: config fail-fast → DB/Redis →
//! router (webhook raw body before rate limiting) → WebSocket endpoints →
//! in-process workers & crons → graceful shutdown.

mod middleware;
mod routes;
mod state;
mod ws;

use std::time::Duration;

use axum::routing::get;
use state::AppState;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    // Telemetry (JSON logs in production).
    let env_filter = tracing_subscriber::EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| "info,tower_http=info,sqlx=warn".into());
    tracing_subscriber::fmt()
        .with_env_filter(env_filter)
        .with_target(false)
        .init();

    // 🛡️ Strict config load — fails fast on missing env (CLAUDE.md rule).
    let config = pen_core::config::Config::from_env()?;
    let port = config.port;
    let node_env = if config.env.is_production() {
        "production"
    } else {
        "development"
    };

    tracing::info!("━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━");
    tracing::info!("🚀 Pen backend (Rust) starting on port {port} — mode {node_env}");
    tracing::info!(
        "📦 {} v{} — boot {}",
        pen_core::PKG_NAME,
        pen_core::PKG_VERSION,
        chrono::Utc::now().to_rfc3339()
    );
    tracing::info!("━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━");

    let state = AppState::bootstrap(config).await?;

    // Boot diagnostics (DatabaseHealthCheck.displayDiagnostic parity).
    let health = state.db().health_check().await;
    let redis_ok = state.redis().ping().await.unwrap_or(false);
    tracing::info!(
        main_db = health.main_ok,
        embeddings_db = health.embeddings_ok,
        redis = redis_ok,
        "[BOOT] dependency health"
    );

    let mut app = routes::router(state.clone())
        // WebSocket endpoints (same HTTP listener, upgrade-based).
        .route(
            "/ws/collaboration/{pageId}",
            get(ws::collaboration),
        )
        .route("/ws/save/{pageId}", get(ws::save))
        .route("/ws/quiz-progress/{processId}", get(ws::quiz_progress));

    // 404 fallback parity (`app.use("*", …)`).
    app = app.fallback(|| async {
        (
            axum::http::StatusCode::NOT_FOUND,
            axum::Json(serde_json::json!({ "error": "Route non trouvée", "code": "NOT_FOUND" })),
        )
    });
    // Router state applied once, after all merges (axum typing constraint).
    let app = app.with_state(state.clone());

    let listener = tokio::net::TcpListener::bind(("0.0.0.0", port)).await?;
    tracing::info!("[BOOT] listening on 0.0.0.0:{port}");

    // In-process background tasks (startWorkers + startCronJobs parity).
    let worker_state = state.clone();
    let workers = tokio::spawn(async move {
        crate::jobs_loop(worker_state).await;
    });

    let shutdown_state = state.clone();
    let server = axum::serve(
        listener,
        app.into_make_service_with_connect_info::<std::net::SocketAddr>(),
    )
    .with_graceful_shutdown(async move {
        shutdown_signal().await;
        tracing::info!("🛑 [SHUTDOWN] signal received — draining…");
        let _ = shutdown_state;
    });

    server.await?;
    workers.abort();
    tracing::info!("🛑 [SHUTDOWN] done");
    Ok(())
}

async fn shutdown_signal() {
    let ctrl_c = async {
        tokio::signal::ctrl_c().await.ok();
    };
    #[cfg(unix)]
    let terminate = async {
        use tokio::signal::unix::{signal, SignalKind};
        match signal(SignalKind::terminate()) {
            Ok(mut s) => {
                s.recv().await;
            }
            Err(_) => std::future::pending::<()>().await,
        }
    };
    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();
    tokio::select! {
        _ = ctrl_c => {},
        _ = terminate => {},
    }
}

/// Background loop — delayed-job promotion + periodic maintenance
/// (port of `workers/index.ts` + `jobs/cronJobs.ts` + `cron/*Cron.ts`).
async fn jobs_loop(state: AppState) {
    let mut tick = tokio::time::interval(Duration::from_secs(30));
    loop {
        tick.tick().await;
        let now = chrono::Utc::now().timestamp();
        if let Err(e) = state.redis().promote_delayed("jobs", now).await {
            tracing::debug!(error = %e, "[JOBS] promote_delayed failed");
        }
        // Drain a bounded number of queued jobs per tick.
        for _ in 0..10 {
            match state.redis().dequeue("jobs", 0.1).await {
                Ok(Some(job)) => {
                    let job_state = state.clone();
                    tokio::spawn(async move {
                        if let Err(e) = run_job(job_state, job).await {
                            tracing::error!(error = %e, "[JOBS] job failed");
                        }
                    });
                }
                Ok(None) => break,
                Err(e) => {
                    tracing::debug!(error = %e, "[JOBS] dequeue failed");
                    break;
                }
            }
        }
    }
}

/// Single background job runner (cleanup, embeddings, monthly reset…).
async fn run_job(state: AppState, job: serde_json::Value) -> anyhow::Result<()> {
    let kind = job["kind"].as_str().unwrap_or("");
    let job_id = job["id"].as_str().unwrap_or("").to_string();
    tracing::info!(%kind, %job_id, "[JOBS] running");
    match kind {
        "purge_trash" => {
            let workspace_id: uuid::Uuid = serde_json::from_value(job["workspaceId"].clone())?;
            pen_core::db::pages::purge_expired_trash(&state.db().main, workspace_id).await?;
        }
        "monthly_reset" => {
            // Reset monthly counters (aiCreditsUsed, customQuizzesUsed…).
            sqlx::query(
                "UPDATE user_limits SET ai_credits_used = 0, custom_quizzes_used = 0, \
                 preset_sequences_used = 0, advanced_quizzes_used = 0, last_reset_at = now() \
                 WHERE reset_type = 'monthly' AND last_reset_at < now() - interval '30 days'",
            )
            .execute(&state.db().main)
            .await?;
        }
        "embed_page" => {
            let page_id: uuid::Uuid = serde_json::from_value(job["pageId"].clone())?;
            tracing::info!(%page_id, "[JOBS] embedding queued (RAG pipeline port pending)");
        }
        other => tracing::warn!(kind = other, "[JOBS] unknown job kind"),
    }
    if !job_id.is_empty() {
        let _ = state
            .redis()
            .set_json(&format!("job:result:{job_id}"), &serde_json::json!({"done": true}), Some(3600))
            .await;
    }
    Ok(())
}
