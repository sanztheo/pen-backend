//! AI conversations, messages, agents, admin models.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::FromRow;

#[derive(Debug, Clone, FromRow, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AIConversation {
    pub id: uuid::Uuid,
    pub user_id: String,
    pub workspace_id: Option<uuid::Uuid>,
    pub title: String,
    pub status: String,
    pub active_stream_id: Option<String>,
    pub is_active: bool,
    pub message_count: i32,
    pub last_message_at: Option<DateTime<Utc>>,
    pub metadata: serde_json::Value,
    pub agent_id: Option<String>,
    pub agent_type: Option<String>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, FromRow, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AIMessage {
    pub id: uuid::Uuid,
    pub conversation_id: uuid::Uuid,
    pub role: String,
    pub content: String,
    pub mentions: Option<serde_json::Value>,
    pub files: Option<serde_json::Value>,
    pub wikipedia_sources: Option<serde_json::Value>,
    pub mode: Option<String>,
    pub page_id: Option<uuid::Uuid>,
    pub page_title: Option<String>,
    pub is_page_deleted: Option<bool>,
    pub page_creation_data: Option<serde_json::Value>,
    pub thinking: Option<String>,
    pub tool_calls: Option<serde_json::Value>,
    pub used_fallback: Option<bool>,
    pub credits_used: Option<f64>,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, FromRow, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CustomAgent {
    pub id: uuid::Uuid,
    pub user_id: String,
    pub name: String,
    pub emoji: String,
    pub description: String,
    pub system_prompt: String,
    pub is_active: bool,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, FromRow, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentFavorite {
    pub id: uuid::Uuid,
    pub user_id: String,
    pub agent_id: String,
    pub agent_type: String,
    pub used_at: DateTime<Utc>,
}

#[derive(Debug, Clone, FromRow, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AdminAlert {
    pub id: uuid::Uuid,
    #[serde(rename = "type")]
    pub alert_type: String,
    pub severity: String,
    pub message: String,
    pub metadata: serde_json::Value,
    pub acknowledged: bool,
    pub acknowledged_by: Option<String>,
    pub acknowledged_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, FromRow, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Update {
    pub id: uuid::Uuid,
    pub version: String,
    pub title: String,
    pub content: String,
    pub is_published: bool,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, FromRow, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OpenaiUsageLog {
    pub id: uuid::Uuid,
    pub user_id: Option<String>,
    pub model: String,
    pub prompt_tokens: i32,
    pub completion_tokens: i32,
    pub total_tokens: i32,
    pub cost_usd: Option<f64>,
    pub source: Option<String>,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, FromRow, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BetaWaitlist {
    pub id: uuid::Uuid,
    pub email: String,
    pub user_id: Option<String>,
    pub name: String,
    pub joined_at: DateTime<Utc>,
    pub notified_at: Option<DateTime<Utc>>,
}

/// One chat message as sent by the client to `/api/ai/chat` (Vercel AI SDK wire).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatRequestMessage {
    pub role: String,
    #[serde(default)]
    pub content: serde_json::Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatRequest {
    #[serde(default)]
    pub messages: Vec<ChatRequestMessage>,
    #[serde(default)]
    pub model_selection: Option<String>,
    #[serde(default)]
    pub model_id: Option<String>,
    #[serde(default)]
    pub conversation_id: Option<uuid::Uuid>,
    #[serde(default)]
    pub workspace_id: Option<uuid::Uuid>,
    #[serde(default)]
    pub mode: Option<String>,
}
