//! Agent marketplace persistence (custom agents, favorites).

use anyhow::Result;
use sqlx::PgPool;
use uuid::Uuid;

use crate::models::{AgentFavorite, CustomAgent};

const AGENT_COLUMNS: &str = "id, user_id, name, emoji, description, system_prompt, is_active, created_at, updated_at";

pub async fn list_custom(pool: &PgPool, user_id: &str) -> Result<Vec<CustomAgent>> {
    let agents = sqlx::query_as::<_, CustomAgent>(&format!(
        "SELECT {AGENT_COLUMNS} FROM custom_agents WHERE user_id = $1 AND is_active = true ORDER BY created_at DESC"
    ))
    .bind(user_id)
    .fetch_all(pool)
    .await?;
    Ok(agents)
}

pub async fn get_custom(pool: &PgPool, id: Uuid) -> Result<Option<CustomAgent>> {
    let agent = sqlx::query_as::<_, CustomAgent>(&format!(
        "SELECT {AGENT_COLUMNS} FROM custom_agents WHERE id = $1"
    ))
    .bind(id)
    .fetch_optional(pool)
    .await?;
    Ok(agent)
}

#[allow(clippy::too_many_arguments)]
pub async fn create_custom(
    pool: &PgPool,
    user_id: &str,
    name: &str,
    emoji: &str,
    description: &str,
    system_prompt: &str,
) -> Result<CustomAgent> {
    let agent = sqlx::query_as::<_, CustomAgent>(&format!(
        r#"
        INSERT INTO custom_agents (id, user_id, name, emoji, description, system_prompt, is_active, created_at, updated_at)
        VALUES (gen_random_uuid(), $1, $2, $3, $4, $5, true, now(), now())
        RETURNING {AGENT_COLUMNS}
        "#
    ))
    .bind(user_id)
    .bind(name)
    .bind(emoji)
    .bind(description)
    .bind(system_prompt)
    .fetch_one(pool)
    .await?;
    Ok(agent)
}

pub async fn update_custom(
    pool: &PgPool,
    id: Uuid,
    name: Option<&str>,
    emoji: Option<&str>,
    description: Option<&str>,
    system_prompt: Option<&str>,
) -> Result<CustomAgent> {
    let agent = sqlx::query_as::<_, CustomAgent>(&format!(
        r#"
        UPDATE custom_agents SET
            name = COALESCE($2, name), emoji = COALESCE($3, emoji),
            description = COALESCE($4, description), system_prompt = COALESCE($5, system_prompt),
            updated_at = now()
        WHERE id = $1
        RETURNING {AGENT_COLUMNS}
        "#
    ))
    .bind(id)
    .bind(name)
    .bind(emoji)
    .bind(description)
    .bind(system_prompt)
    .fetch_one(pool)
    .await?;
    Ok(agent)
}

pub async fn deactivate_custom(pool: &PgPool, id: Uuid) -> Result<()> {
    sqlx::query("UPDATE custom_agents SET is_active = false, updated_at = now() WHERE id = $1")
        .bind(id)
        .execute(pool)
        .await?;
    Ok(())
}

pub async fn list_favorites(pool: &PgPool, user_id: &str) -> Result<Vec<AgentFavorite>> {
    let favs = sqlx::query_as::<_, AgentFavorite>(
        "SELECT id, user_id, agent_id, agent_type, used_at FROM agent_favorites WHERE user_id = $1 ORDER BY used_at DESC",
    )
    .bind(user_id)
    .fetch_all(pool)
    .await?;
    Ok(favs)
}

pub async fn add_favorite(
    pool: &PgPool,
    user_id: &str,
    agent_id: &str,
    agent_type: &str,
) -> Result<AgentFavorite> {
    let fav = sqlx::query_as::<_, AgentFavorite>(
        r#"
        INSERT INTO agent_favorites (id, user_id, agent_id, agent_type, used_at)
        VALUES (gen_random_uuid(), $1, $2, $3, now())
        ON CONFLICT (user_id, agent_id, agent_type) DO UPDATE SET used_at = now()
        RETURNING id, user_id, agent_id, agent_type, used_at
        "#,
    )
    .bind(user_id)
    .bind(agent_id)
    .bind(agent_type)
    .fetch_one(pool)
    .await?;
    Ok(fav)
}

pub async fn remove_favorite(pool: &PgPool, user_id: &str, agent_id: &str) -> Result<()> {
    sqlx::query("DELETE FROM agent_favorites WHERE user_id = $1 AND agent_id = $2")
        .bind(user_id)
        .bind(agent_id)
        .execute(pool)
        .await?;
    Ok(())
}
