//! Page persistence — tree, trash (soft delete), snapshots, GDPR deletion audit.

use anyhow::Result;
use sqlx::PgPool;
use uuid::Uuid;

use crate::models::{DeletionAuditLog, Page};

const PAGE_COLUMNS: &str = "id, workspace_id, project_id, parent_id, created_by, title, slug, icon, icon_color, position, is_pinned, is_archived, archived_at, archived_root_id, archived_root_type, archived_position, block_note_content, created_at, updated_at";

#[allow(clippy::too_many_arguments)]
pub async fn create(
    pool: &PgPool,
    workspace_id: Uuid,
    project_id: Option<Uuid>,
    parent_id: Option<Uuid>,
    created_by: &str,
    title: &str,
    icon: Option<&str>,
    icon_color: Option<&str>,
    content: Option<&serde_json::Value>,
) -> Result<Page> {
    let page = sqlx::query_as::<_, Page>(&format!(
        r#"
        INSERT INTO pages (id, workspace_id, project_id, parent_id, created_by, title,
                           icon, icon_color, block_note_content, position,
                           created_at, updated_at)
        VALUES (gen_random_uuid(), $1, $2, $3, $4, $5, $6, $7, $8,
                (SELECT COALESCE(MAX(position) + 1, 0) FROM pages
                 WHERE workspace_id = $1 AND parent_id IS NOT DISTINCT FROM $3 AND project_id IS NOT DISTINCT FROM $2),
                now(), now())
        RETURNING {PAGE_COLUMNS}
        "#
    ))
    .bind(workspace_id)
    .bind(project_id)
    .bind(parent_id)
    .bind(created_by)
    .bind(title)
    .bind(icon)
    .bind(icon_color)
    .bind(content)
    .fetch_one(pool)
    .await?;
    Ok(page)
}

pub async fn get(pool: &PgPool, id: Uuid) -> Result<Option<Page>> {
    let page =
        sqlx::query_as::<_, Page>(&format!("SELECT {PAGE_COLUMNS} FROM pages WHERE id = $1"))
            .bind(id)
            .fetch_optional(pool)
            .await?;
    Ok(page)
}

pub async fn list_by_workspace(
    pool: &PgPool,
    workspace_id: Uuid,
    include_archived: bool,
) -> Result<Vec<Page>> {
    let list = sqlx::query_as::<_, Page>(&format!(
        "SELECT {PAGE_COLUMNS} FROM pages WHERE workspace_id = $1 AND ($2 OR is_archived = false) ORDER BY position ASC, created_at ASC"
    ))
    .bind(workspace_id)
    .bind(include_archived)
    .fetch_all(pool)
    .await?;
    Ok(list)
}

pub async fn list_by_project(pool: &PgPool, project_id: Uuid) -> Result<Vec<Page>> {
    let list = sqlx::query_as::<_, Page>(&format!(
        "SELECT {PAGE_COLUMNS} FROM pages WHERE project_id = $1 AND is_archived = false ORDER BY position ASC"
    ))
    .bind(project_id)
    .fetch_all(pool)
    .await?;
    Ok(list)
}

#[allow(clippy::too_many_arguments)]
pub async fn update(
    pool: &PgPool,
    id: Uuid,
    title: Option<&str>,
    icon: Option<&str>,
    icon_color: Option<&str>,
    content: Option<&serde_json::Value>,
    parent_id: Option<Uuid>,
    project_id: Option<Uuid>,
) -> Result<Page> {
    let page = sqlx::query_as::<_, Page>(&format!(
        r#"
        UPDATE pages SET
            title = COALESCE($2, title),
            icon = COALESCE($3, icon),
            icon_color = COALESCE($4, icon_color),
            block_note_content = COALESCE($5, block_note_content),
            parent_id = COALESCE($6, parent_id),
            project_id = COALESCE($7, project_id),
            updated_at = now()
        WHERE id = $1
        RETURNING {PAGE_COLUMNS}
        "#
    ))
    .bind(id)
    .bind(title)
    .bind(icon)
    .bind(icon_color)
    .bind(content)
    .bind(parent_id)
    .bind(project_id)
    .fetch_one(pool)
    .await?;
    Ok(page)
}

/// Save content and keep an edit snapshot (`page_edit_snapshots`).
pub async fn save_content_with_snapshot(
    pool: &PgPool,
    id: Uuid,
    content: &serde_json::Value,
) -> Result<Page> {
    let mut tx = pool.begin().await?;
    let page = sqlx::query_as::<_, Page>(&format!(
        r#"UPDATE pages SET block_note_content = $2, updated_at = now() WHERE id = $1 RETURNING {PAGE_COLUMNS}"#
    ))
    .bind(id)
    .bind(content)
    .fetch_one(&mut *tx)
    .await?;
    sqlx::query(
        "INSERT INTO page_edit_snapshots (id, page_id, content, created_at) VALUES ($1, $2, $3, now())",
    )
    .bind(uuid::Uuid::new_v4().to_string())
    .bind(id)
    .bind(content)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(page)
}

pub async fn set_pinned(pool: &PgPool, id: Uuid, pinned: bool) -> Result<Page> {
    let page = sqlx::query_as::<_, Page>(&format!(
        "UPDATE pages SET is_pinned = $2, updated_at = now() WHERE id = $1 RETURNING {PAGE_COLUMNS}"
    ))
    .bind(id)
    .bind(pinned)
    .fetch_one(pool)
    .await?;
    Ok(page)
}

pub async fn set_position(pool: &PgPool, id: Uuid, position: i32) -> Result<()> {
    sqlx::query("UPDATE pages SET position = $2, updated_at = now() WHERE id = $1")
        .bind(id)
        .bind(position)
        .execute(pool)
        .await?;
    Ok(())
}

/// Move a page (and its subtree) to trash.
pub async fn archive(pool: &PgPool, id: Uuid) -> Result<Page> {
    let page = sqlx::query_as::<_, Page>(&format!(
        r#"UPDATE pages SET is_archived = true, archived_at = now(),
                            archived_root_id = id, archived_root_type = 'page', updated_at = now()
           WHERE id = $1 RETURNING {PAGE_COLUMNS}"#
    ))
    .bind(id)
    .fetch_one(pool)
    .await?;
    Ok(page)
}

pub async fn restore(pool: &PgPool, id: Uuid) -> Result<Page> {
    let page = sqlx::query_as::<_, Page>(&format!(
        r#"UPDATE pages SET is_archived = false, archived_at = NULL,
                            archived_root_id = NULL, archived_root_type = NULL, updated_at = now()
           WHERE id = $1 RETURNING {PAGE_COLUMNS}"#
    ))
    .bind(id)
    .fetch_one(pool)
    .await?;
    Ok(page)
}

/// Collect a page subtree (itself + descendants) as ids.
pub async fn subtree_ids<'e, E: sqlx::PgExecutor<'e>>(
    executor: E,
    root_id: Uuid,
) -> Result<Vec<Uuid>> {
    let ids = sqlx::query_scalar::<_, Uuid>(
        r#"
        WITH RECURSIVE tree AS (
            SELECT id FROM pages WHERE id = $1
            UNION ALL
            SELECT p.id FROM pages p JOIN tree t ON p.parent_id = t.id
        )
        SELECT id FROM tree
        "#,
    )
    .bind(root_id)
    .fetch_all(executor)
    .await?;
    Ok(ids)
}

/// GDPR-durable trash deletion: deletes the subtree and records the audit row
/// AFTER the successful delete (see `DeletionAuditLog` in the schema).
pub async fn purge_subtree(
    pool: &PgPool,
    workspace_id: Uuid,
    user_id: Option<&str>,
    action: &str,
    root_ids: &[Uuid],
) -> Result<DeletionAuditLog> {
    let mut tx = pool.begin().await?;
    let mut descendant_ids: Vec<Uuid> = Vec::new();
    for root in root_ids {
        let ids = subtree_ids(&mut *tx, *root).await?;
        descendant_ids.extend(ids);
    }
    descendant_ids.sort();
    descendant_ids.dedup();

    if !descendant_ids.is_empty() {
        sqlx::query("DELETE FROM pages WHERE id = ANY($1)")
            .bind(&descendant_ids)
            .execute(&mut *tx)
            .await?;
    }

    let total_count = descendant_ids.len() as i32;
    let audit = sqlx::query_as::<_, DeletionAuditLog>(
        r#"
        INSERT INTO deletion_audit_log (id, workspace_id, user_id, action, root_ids, descendant_ids, total_count, created_at)
        VALUES (gen_random_uuid(), $1, $2, $3, $4, $5, $6, now())
        RETURNING id, workspace_id, user_id, action, root_ids, descendant_ids, total_count, created_at
        "#,
    )
    .bind(workspace_id)
    .bind(user_id)
    .bind(action)
    .bind(root_ids)
    .bind(&descendant_ids)
    .bind(total_count)
    .fetch_one(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(audit)
}

/// Full-text-ish search over titles/slugs (ILIKE).
pub async fn search(
    pool: &PgPool,
    workspace_id: Option<Uuid>,
    pattern: &str,
) -> Result<Vec<Page>> {
    let rows = sqlx::query_as::<_, Page>(&format!(
        r#"SELECT {PAGE_COLUMNS} FROM pages
           WHERE ($1::uuid IS NULL OR workspace_id = $1)
             AND is_archived = false
             AND (title ILIKE $2 OR slug ILIKE $2)
           ORDER BY updated_at DESC
           LIMIT 50"#
    ))
    .bind(workspace_id)
    .bind(pattern)
    .fetch_all(pool)
    .await?;
    Ok(rows)
}

/// Purge every page archived more than 30 days ago in a workspace.
pub async fn purge_expired_trash(
    pool: &PgPool,
    workspace_id: Uuid,
) -> Result<DeletionAuditLog> {
    let roots: Vec<Uuid> = sqlx::query_scalar::<_, Uuid>(
        r#"SELECT id FROM pages
           WHERE workspace_id = $1 AND is_archived = true
             AND archived_root_id = id
             AND archived_at < now() - interval '30 days'"#,
    )
    .bind(workspace_id)
    .fetch_all(pool)
    .await?;
    purge_subtree(pool, workspace_id, None, "purge_30d", &roots).await
}
