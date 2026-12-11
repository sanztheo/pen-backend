//! Yjs document persistence (Postgres-backed CRDT snapshots).
//!
//! Port of `src/lib/y-prisma.ts` (`PrismaPersistence`): a full document
//! snapshot in `yjs_documents` plus an append-only `yjs_updates` log.

use anyhow::Result;
use sqlx::PgPool;
use uuid::Uuid;

/// Load the latest snapshot for a page, if any.
pub async fn load_document(pool: &PgPool, page_id: Uuid) -> Result<Option<Vec<u8>>> {
    let data = sqlx::query_scalar::<_, Vec<u8>>(
        "SELECT data FROM yjs_documents WHERE page_id = $1",
    )
    .bind(page_id)
    .fetch_optional(pool)
    .await?;
    Ok(data)
}

/// Save (upsert) the document snapshot and append the update to the log.
pub async fn save_document(pool: &PgPool, page_id: Uuid, data: &[u8]) -> Result<()> {
    let mut tx = pool.begin().await?;
    sqlx::query(
        r#"
        INSERT INTO yjs_documents (id, page_id, data, created_at, updated_at)
        VALUES ($1, $2, $3, now(), now())
        ON CONFLICT (page_id) DO UPDATE SET data = EXCLUDED.data, updated_at = now()
        "#,
    )
    .bind(uuid::Uuid::new_v4().to_string())
    .bind(page_id)
    .bind(data)
    .execute(&mut *tx)
    .await?;

    // Keep the update log for offline reconciliation (see yjs_updates).
    let document_id: String =
        sqlx::query_scalar("SELECT id FROM yjs_documents WHERE page_id = $1")
            .bind(page_id)
            .fetch_one(&mut *tx)
            .await?;
    sqlx::query(
        "INSERT INTO yjs_updates (id, document_id, data, created_at) VALUES ($1, $2, $3, now())",
    )
    .bind(uuid::Uuid::new_v4().to_string())
    .bind(document_id)
    .bind(data)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(())
}

/// Append a single incremental update (cheap path used on every delta).
pub async fn append_update(pool: &PgPool, page_id: Uuid, update: &[u8]) -> Result<()> {
    sqlx::query(
        r#"
        INSERT INTO yjs_updates (id, document_id, data, created_at)
        SELECT $1, d.id, $3, now() FROM yjs_documents d WHERE d.page_id = $2
        ON CONFLICT (id) DO NOTHING
        "#,
    )
    .bind(uuid::Uuid::new_v4().to_string())
    .bind(page_id)
    .bind(update)
    .execute(pool)
    .await?;
    Ok(())
}

/// Trim the update log once a fresh snapshot has been persisted.
pub async fn trim_updates(pool: &PgPool, page_id: Uuid) -> Result<()> {
    sqlx::query(
        r#"
        DELETE FROM yjs_updates u USING yjs_documents d
        WHERE u.document_id = d.id AND d.page_id = $1
        "#,
    )
    .bind(page_id)
    .execute(pool)
    .await?;
    Ok(())
}
