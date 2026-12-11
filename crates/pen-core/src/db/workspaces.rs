//! Workspace persistence + access control queries.

use anyhow::Result;
use sqlx::PgPool;
use uuid::Uuid;

use crate::models::{Workspace, WorkspaceMember};

pub async fn create(
    pool: &PgPool,
    owner_id: &str,
    name: &str,
    description: Option<&str>,
    color: Option<&str>,
) -> Result<Workspace> {
    let ws = sqlx::query_as::<_, Workspace>(
        r#"
        INSERT INTO workspaces (id, name, description, color, owner_id, created_at, updated_at, last_activity_at)
        VALUES (gen_random_uuid(), $1, $2, COALESCE($3, '#3B82F6'), $4, now(), now(), now())
        RETURNING id, name, description, color, owner_id, is_archived, created_at, updated_at, last_activity_at
        "#,
    )
    .bind(name)
    .bind(description)
    .bind(color)
    .bind(owner_id)
    .fetch_one(pool)
    .await?;
    Ok(ws)
}

pub async fn get(pool: &PgPool, id: Uuid) -> Result<Option<Workspace>> {
    let ws = sqlx::query_as::<_, Workspace>(
        r#"SELECT id, name, description, color, owner_id, is_archived, created_at, updated_at, last_activity_at
           FROM workspaces WHERE id = $1"#,
    )
    .bind(id)
    .fetch_optional(pool)
    .await?;
    Ok(ws)
}

/// Workspaces the user owns or is an active member of.
pub async fn list_for_user(pool: &PgPool, user_id: &str) -> Result<Vec<Workspace>> {
    let list = sqlx::query_as::<_, Workspace>(
        r#"
        SELECT DISTINCT w.id, w.name, w.description, w.color, w.owner_id, w.is_archived,
                        w.created_at, w.updated_at, w.last_activity_at
        FROM workspaces w
        LEFT JOIN workspace_members m ON m.workspace_id = w.id AND m.user_id = $1 AND m.is_active = true
        WHERE w.owner_id = $1 OR m.id IS NOT NULL
        ORDER BY w.last_activity_at DESC
        "#,
    )
    .bind(user_id)
    .fetch_all(pool)
    .await?;
    Ok(list)
}

pub async fn update(
    pool: &PgPool,
    id: Uuid,
    name: Option<&str>,
    description: Option<&str>,
    color: Option<&str>,
) -> Result<Workspace> {
    let ws = sqlx::query_as::<_, Workspace>(
        r#"
        UPDATE workspaces SET
            name = COALESCE($2, name),
            description = COALESCE($3, description),
            color = COALESCE($4, color),
            updated_at = now()
        WHERE id = $1
        RETURNING id, name, description, color, owner_id, is_archived, created_at, updated_at, last_activity_at
        "#,
    )
    .bind(id)
    .bind(name)
    .bind(description)
    .bind(color)
    .fetch_one(pool)
    .await?;
    Ok(ws)
}

pub async fn touch_activity(pool: &PgPool, id: Uuid) -> Result<()> {
    sqlx::query("UPDATE workspaces SET last_activity_at = now() WHERE id = $1")
        .bind(id)
        .execute(pool)
        .await?;
    Ok(())
}

pub async fn delete(pool: &PgPool, id: Uuid) -> Result<()> {
    sqlx::query("DELETE FROM workspaces WHERE id = $1")
        .bind(id)
        .execute(pool)
        .await?;
    Ok(())
}

/// True when the user may access the workspace (owner or active member).
pub async fn has_access(pool: &PgPool, workspace_id: Uuid, user_id: &str) -> Result<bool> {
    let ok = sqlx::query_scalar::<_, bool>(
        r#"
        SELECT EXISTS (
            SELECT 1 FROM workspaces w
            LEFT JOIN workspace_members m
              ON m.workspace_id = w.id AND m.user_id = $2 AND m.is_active = true
            WHERE w.id = $1 AND (w.owner_id = $2 OR m.id IS NOT NULL)
        )
        "#,
    )
    .bind(workspace_id)
    .bind(user_id)
    .fetch_one(pool)
    .await?;
    Ok(ok)
}

pub async fn is_owner(pool: &PgPool, workspace_id: Uuid, user_id: &str) -> Result<bool> {
    let ok = sqlx::query_scalar::<_, bool>(
        "SELECT EXISTS (SELECT 1 FROM workspaces WHERE id = $1 AND owner_id = $2)",
    )
    .bind(workspace_id)
    .bind(user_id)
    .fetch_one(pool)
    .await?;
    Ok(ok)
}

pub async fn list_members(pool: &PgPool, workspace_id: Uuid) -> Result<Vec<WorkspaceMember>> {
    let members = sqlx::query_as::<_, WorkspaceMember>(
        r#"SELECT id, workspace_id, user_id, role, permissions, invited_by, invited_at, joined_at, is_active
           FROM workspace_members WHERE workspace_id = $1 ORDER BY invited_at"#,
    )
    .bind(workspace_id)
    .fetch_all(pool)
    .await?;
    Ok(members)
}

pub async fn add_member(pool: &PgPool, workspace_id: Uuid, user_id: &str, role: &str, invited_by: &str) -> Result<WorkspaceMember> {
    let member = sqlx::query_as::<_, WorkspaceMember>(
        r#"
        INSERT INTO workspace_members (id, workspace_id, user_id, role, invited_by, invited_at, joined_at, is_active)
        VALUES (gen_random_uuid(), $1, $2, $3, $4, now(), now(), true)
        ON CONFLICT (workspace_id, user_id) DO UPDATE SET is_active = true, role = EXCLUDED.role
        RETURNING id, workspace_id, user_id, role, permissions, invited_by, invited_at, joined_at, is_active
        "#,
    )
    .bind(workspace_id)
    .bind(user_id)
    .bind(role)
    .bind(invited_by)
    .fetch_one(pool)
    .await?;
    Ok(member)
}

pub async fn remove_member(pool: &PgPool, workspace_id: Uuid, user_id: &str) -> Result<()> {
    sqlx::query(
        "UPDATE workspace_members SET is_active = false WHERE workspace_id = $1 AND user_id = $2",
    )
    .bind(workspace_id)
    .bind(user_id)
    .execute(pool)
    .await?;
    Ok(())
}
