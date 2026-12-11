//! AI conversation + message persistence.

use anyhow::Result;
use sqlx::PgPool;
use uuid::Uuid;

use crate::models::{AIConversation, AIMessage};

const CONV_COLUMNS: &str = "id, user_id, workspace_id, title, status::text AS status, active_stream_id, is_active, message_count, last_message_at, metadata, agent_id, agent_type, created_at, updated_at";
const MSG_COLUMNS: &str = "id, conversation_id, role::text AS role, content, mentions, files, wikipedia_sources, mode, page_id, page_title, is_page_deleted, page_creation_data, thinking, tool_calls, used_fallback, credits_used, created_at";

pub async fn create(
    pool: &PgPool,
    user_id: &str,
    workspace_id: Option<Uuid>,
    title: &str,
    metadata: Option<&serde_json::Value>,
) -> Result<AIConversation> {
    let conv = sqlx::query_as::<_, AIConversation>(&format!(
        r#"
        INSERT INTO ai_conversations (id, user_id, workspace_id, title, status, is_active, message_count, metadata, created_at, updated_at)
        VALUES (gen_random_uuid(), $1, $2, $3, 'IDLE', true, 0, COALESCE($4, '{{}}'), now(), now())
        RETURNING {CONV_COLUMNS}
        "#
    ))
    .bind(user_id)
    .bind(workspace_id)
    .bind(title)
    .bind(metadata)
    .fetch_one(pool)
    .await?;
    Ok(conv)
}

pub async fn get(pool: &PgPool, id: Uuid) -> Result<Option<AIConversation>> {
    let conv = sqlx::query_as::<_, AIConversation>(&format!(
        "SELECT {CONV_COLUMNS} FROM ai_conversations WHERE id = $1"
    ))
    .bind(id)
    .fetch_optional(pool)
    .await?;
    Ok(conv)
}

pub async fn list_for_user(pool: &PgPool, user_id: &str, workspace_id: Option<Uuid>) -> Result<Vec<AIConversation>> {
    let list = sqlx::query_as::<_, AIConversation>(&format!(
        r#"SELECT {CONV_COLUMNS} FROM ai_conversations
           WHERE user_id = $1 AND is_active = true AND ($2::uuid IS NULL OR workspace_id = $2)
           ORDER BY updated_at DESC LIMIT 100"#
    ))
    .bind(user_id)
    .bind(workspace_id)
    .fetch_all(pool)
    .await?;
    Ok(list)
}

pub async fn update_title(pool: &PgPool, id: Uuid, title: &str) -> Result<AIConversation> {
    let conv = sqlx::query_as::<_, AIConversation>(&format!(
        "UPDATE ai_conversations SET title = $2, updated_at = now() WHERE id = $1 RETURNING {CONV_COLUMNS}"
    ))
    .bind(id)
    .bind(title)
    .fetch_one(pool)
    .await?;
    Ok(conv)
}

pub async fn set_active_stream(pool: &PgPool, id: Uuid, stream_id: Option<&str>, status: &str) -> Result<()> {
    sqlx::query(
        "UPDATE ai_conversations SET active_stream_id = $2, status = $3, updated_at = now() WHERE id = $1",
    )
    .bind(id)
    .bind(stream_id)
    .bind(status)
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn soft_delete(pool: &PgPool, id: Uuid) -> Result<()> {
    sqlx::query("UPDATE ai_conversations SET is_active = false, updated_at = now() WHERE id = $1")
        .bind(id)
        .execute(pool)
        .await?;
    Ok(())
}

pub async fn add_message(
    pool: &PgPool,
    conversation_id: Uuid,
    role: &str,
    content: &str,
    extra: &MessageExtra<'_>,
) -> Result<AIMessage> {
    let mut tx = pool.begin().await?;
    let msg = sqlx::query_as::<_, AIMessage>(&format!(
        r#"
        INSERT INTO ai_messages (id, conversation_id, role, content, mentions, mode, page_id, page_title,
                                 page_creation_data, thinking, tool_calls, used_fallback, credits_used, created_at)
        VALUES (gen_random_uuid(), $1, $2::text::"AIMessageRole", $3, COALESCE($4, '[]'), $5, $6, $7, $8, $9, COALESCE($10, '[]'), $11, $12, now())
        RETURNING {MSG_COLUMNS}
        "#
    ))
    .bind(conversation_id)
    .bind(role)
    .bind(content)
    .bind(extra.mentions)
    .bind(extra.mode)
    .bind(extra.page_id)
    .bind(extra.page_title)
    .bind(extra.page_creation_data)
    .bind(extra.thinking)
    .bind(extra.tool_calls)
    .bind(extra.used_fallback)
    .bind(extra.credits_used)
    .fetch_one(&mut *tx)
    .await?;
    sqlx::query(
        r#"UPDATE ai_conversations
           SET message_count = message_count + 1, last_message_at = now(), updated_at = now()
           WHERE id = $1"#,
    )
    .bind(conversation_id)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(msg)
}

pub struct MessageExtra<'a> {
    pub mentions: Option<&'a serde_json::Value>,
    pub mode: Option<&'a str>,
    pub page_id: Option<Uuid>,
    pub page_title: Option<&'a str>,
    pub page_creation_data: Option<&'a serde_json::Value>,
    pub thinking: Option<&'a str>,
    pub tool_calls: Option<&'a serde_json::Value>,
    pub used_fallback: Option<bool>,
    pub credits_used: Option<f64>,
}

impl Default for MessageExtra<'_> {
    fn default() -> Self {
        Self {
            mentions: None,
            mode: None,
            page_id: None,
            page_title: None,
            page_creation_data: None,
            thinking: None,
            tool_calls: None,
            used_fallback: None,
            credits_used: None,
        }
    }
}

pub async fn list_messages(pool: &PgPool, conversation_id: Uuid, limit: i64) -> Result<Vec<AIMessage>> {
    let msgs = sqlx::query_as::<_, AIMessage>(&format!(
        "SELECT {MSG_COLUMNS} FROM ai_messages WHERE conversation_id = $1 ORDER BY created_at ASC LIMIT $2"
    ))
    .bind(conversation_id)
    .bind(limit)
    .fetch_all(pool)
    .await?;
    Ok(msgs)
}
