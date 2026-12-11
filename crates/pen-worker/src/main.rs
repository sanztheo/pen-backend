//! pen-worker — background jobs & scheduled tasks (Rust rewrite of the
//! BullMQ workers in `src/workers/*` and the crons in `src/cron/*`).

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "info".into()),
        )
        .init();
    tracing::info!("[BOOT] pen-worker starting");
    Ok(())
}
