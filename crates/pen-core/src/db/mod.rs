//! Database layer — dual Postgres pools (main + pgvector embeddings).
//!
//! Replaces `src/lib/prisma.ts` and `src/lib/prismaEmbeddings.ts` with sqlx.

use anyhow::{Context, Result};
use sqlx::postgres::PgPoolOptions;
use sqlx::PgPool;

pub mod agents;
pub mod billing;
pub mod conversations;
pub mod credits;
pub mod misc;
pub mod pages;
pub mod projects;
pub mod quizzes;
pub mod users;
pub mod workspaces;
pub mod yjs;

/// Embedded SQL migrations (generated from the former Prisma schemas).
pub static MIGRATIONS: sqlx::migrate::Migrator = sqlx::migrate!("../../migrations");

#[derive(Clone)]
pub struct Db {
    /// Main application schema (users, workspaces, pages, quizzes…).
    pub main: PgPool,
    /// pgvector schema for RAG embeddings.
    pub embeddings: PgPool,
}

impl Db {
    pub async fn connect(database_url: &str, embedding_database_url: &str) -> Result<Self> {
        let main = PgPoolOptions::new()
            .max_connections(20)
            .min_connections(2)
            .acquire_timeout(std::time::Duration::from_secs(10))
            .connect(database_url)
            .await
            .context("connect DATABASE_URL")?;

        let embeddings = PgPoolOptions::new()
            .max_connections(5)
            .min_connections(1)
            .acquire_timeout(std::time::Duration::from_secs(10))
            .connect(embedding_database_url)
            .await
            .context("connect EMBEDDING_DATABASE_URL")?;

        Ok(Self { main, embeddings })
    }

    /// Run embedded migrations on the main schema (dev-friendly; prod uses
    /// `sqlx migrate run` in the release step — CLAUDE.md: `db:migrate deploy`).
    pub async fn migrate(&self) -> Result<()> {
        MIGRATIONS
            .run(&self.main)
            .await
            .context("run sqlx migrations")?;
        Ok(())
    }

    /// Connection health used by `/health` diagnostics and boot checks.
    pub async fn health_check(&self) -> DbHealth {
        let main_ok = sqlx::query_scalar::<_, i32>("SELECT 1")
            .fetch_one(&self.main)
            .await
            .is_ok();
        let embeddings_ok = sqlx::query_scalar::<_, i32>("SELECT 1")
            .fetch_one(&self.embeddings)
            .await
            .is_ok();
        DbHealth {
            main_ok,
            embeddings_ok,
        }
    }

    /// Boot-time connectivity probe with retries (see `DatabaseHealthCheck`).
    pub async fn test_connection_with_retry(&self, attempts: u32) -> bool {
        for i in 0..attempts {
            if self.health_check().await.main_ok {
                return true;
            }
            tracing::warn!(attempt = i + 1, "[DB] connection attempt failed");
            tokio::time::sleep(std::time::Duration::from_secs(2)).await;
        }
        false
    }
}

#[derive(Debug, Clone, Copy, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DbHealth {
    pub main_ok: bool,
    pub embeddings_ok: bool,
}
