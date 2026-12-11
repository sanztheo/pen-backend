//! Project persistence (tree, archive/trash, pin, reorder).

use anyhow::Result;
use sqlx::PgPool;
use uuid::Uuid;

use crate::models::Project;

#[allow(clippy::too_many_arguments)]
pub async fn create(
    pool: &PgPool,
    workspace_id: Uuid,
    name: &str,
    description: Option<&str>,
    created_by: &str,
    parent_id: Option<Uuid>,
) -> Result<Project> {
    let project = sqlx::query_as::<_, Project>(
        r#"
        INSERT INTO projects (id, workspace_id, name, description, created_by, parent_id,
                              position, settings, created_at, updated_at, last_activity_at)
        VALUES (gen_random_uuid(), $1, $2, $3, $4, $5,
                (SELECT COALESCE(MAX(position) + 1, 0) FROM projects WHERE workspace_id = $1 AND parent_id IS NOT DISTINCT FROM $5),
                '{}', now(), now(), now())
        RETURNING id, workspace_id, name, description, created_by, is_archived, archived_at,
                  archived_root_id, archived_root_type, archived_position, parent_id, position,
                  is_pinned, settings, created_at, updated_at, last_activity_at
        "#,
    )
    .bind(workspace_id)
    .bind(name)
    .bind(description)
    .bind(created_by)
    .bind(parent_id)
    .fetch_one(pool)
    .await?;
    Ok(project)
}

pub async fn get(pool: &PgPool, id: Uuid) -> Result<Option<Project>> {
    let project = sqlx::query_as::<_, Project>(
        r#"SELECT id, workspace_id, name, description, created_by, is_archived, archived_at,
                  archived_root_id, archived_root_type, archived_position, parent_id, position,
                  is_pinned, settings, created_at, updated_at, last_activity_at
           FROM projects WHERE id = $1"#,
    )
    .bind(id)
    .fetch_optional(pool)
    .await?;
    Ok(project)
}

pub async fn list_by_workspace(
    pool: &PgPool,
    workspace_id: Uuid,
    include_archived: bool,
) -> Result<Vec<Project>> {
    let list = sqlx::query_as::<_, Project>(
        r#"
        SELECT id, workspace_id, name, description, created_by, is_archived, archived_at,
               archived_root_id, archived_root_type, archived_position, parent_id, position,
               is_pinned, settings, created_at, updated_at, last_activity_at
        FROM projects
        WHERE workspace_id = $1 AND ($2 OR is_archived = false)
        ORDER BY is_pinned DESC, position ASC, created_at ASC
        "#,
    )
    .bind(workspace_id)
    .bind(include_archived)
    .fetch_all(pool)
    .await?;
    Ok(list)
}

pub async fn update(
    pool: &PgPool,
    id: Uuid,
    name: Option<&str>,
    description: Option<&str>,
) -> Result<Project> {
    let project = sqlx::query_as::<_, Project>(
        r#"
        UPDATE projects SET
            name = COALESCE($2, name),
            description = COALESCE($3, description),
            updated_at = now(),
            last_activity_at = now()
        WHERE id = $1
        RETURNING id, workspace_id, name, description, created_by, is_archived, archived_at,
                  archived_root_id, archived_root_type, archived_position, parent_id, position,
                  is_pinned, settings, created_at, updated_at, last_activity_at
        "#,
    )
    .bind(id)
    .bind(name)
    .bind(description)
    .fetch_one(pool)
    .await?;
    Ok(project)
}

pub async fn set_pinned(pool: &PgPool, id: Uuid, pinned: bool) -> Result<Project> {
    let project = sqlx::query_as::<_, Project>(
        r#"UPDATE projects SET is_pinned = $2, updated_at = now() WHERE id = $1
           RETURNING id, workspace_id, name, description, created_by, is_archived, archived_at,
                     archived_root_id, archived_root_type, archived_position, parent_id, position,
                     is_pinned, settings, created_at, updated_at, last_activity_at"#,
    )
    .bind(id)
    .bind(pinned)
    .fetch_one(pool)
    .await?;
    Ok(project)
}

/// Move to trash (soft delete) — archives the subtree root.
pub async fn archive(pool: &PgPool, id: Uuid) -> Result<Project> {
    let project = sqlx::query_as::<_, Project>(
        r#"UPDATE projects SET is_archived = true, archived_at = now(),
                               archived_root_id = id, archived_root_type = 'project',
                               updated_at = now()
           WHERE id = $1
           RETURNING id, workspace_id, name, description, created_by, is_archived, archived_at,
                     archived_root_id, archived_root_type, archived_position, parent_id, position,
                     is_pinned, settings, created_at, updated_at, last_activity_at"#,
    )
    .bind(id)
    .fetch_one(pool)
    .await?;
    Ok(project)
}

pub async fn restore(pool: &PgPool, id: Uuid) -> Result<Project> {
    let project = sqlx::query_as::<_, Project>(
        r#"UPDATE projects SET is_archived = false, archived_at = NULL,
                               archived_root_id = NULL, archived_root_type = NULL, updated_at = now()
           WHERE id = $1
           RETURNING id, workspace_id, name, description, created_by, is_archived, archived_at,
                     archived_root_id, archived_root_type, archived_position, parent_id, position,
                     is_pinned, settings, created_at, updated_at, last_activity_at"#,
    )
    .bind(id)
    .fetch_one(pool)
    .await?;
    Ok(project)
}

/// Hard delete (cascade removes child projects and pages).
pub async fn delete(pool: &PgPool, id: Uuid) -> Result<()> {
    sqlx::query("DELETE FROM projects WHERE id = $1")
        .bind(id)
        .execute(pool)
        .await?;
    Ok(())
}

pub async fn set_position(pool: &PgPool, id: Uuid, position: i32) -> Result<()> {
    sqlx::query("UPDATE projects SET position = $2, updated_at = now() WHERE id = $1")
        .bind(id)
        .bind(position)
        .execute(pool)
        .await?;
    Ok(())
}
