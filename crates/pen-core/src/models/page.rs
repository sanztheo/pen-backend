//! Pages and their hierarchy/snapshot state.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::FromRow;

#[derive(Debug, Clone, FromRow, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Page {
    pub id: uuid::Uuid,
    pub workspace_id: uuid::Uuid,
    pub project_id: Option<uuid::Uuid>,
    pub parent_id: Option<uuid::Uuid>,
    pub created_by: String,
    pub title: String,
    pub slug: Option<String>,
    pub icon: Option<String>,
    pub icon_color: Option<String>,
    pub position: i32,
    pub is_pinned: bool,
    pub is_archived: bool,
    pub archived_at: Option<DateTime<Utc>>,
    pub archived_root_id: Option<uuid::Uuid>,
    pub archived_root_type: Option<String>,
    pub archived_position: Option<i32>,
    pub block_note_content: Option<serde_json::Value>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, FromRow, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PageEditSnapshot {
    pub id: uuid::Uuid,
    pub page_id: uuid::Uuid,
    pub content: serde_json::Value,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, FromRow, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PageConcepts {
    pub id: uuid::Uuid,
    pub page_id: uuid::Uuid,
    pub concepts: serde_json::Value,
    pub topics: Vec<String>,
    pub generated_at: DateTime<Utc>,
}

/// Request payload for creating pages/projects (see `types/pageCreationData.ts`).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PageCreationData {
    pub title: String,
    #[serde(default)]
    pub content: Option<serde_json::Value>,
    #[serde(default)]
    pub project_id: Option<uuid::Uuid>,
    #[serde(default)]
    pub workspace_id: Option<uuid::Uuid>,
    #[serde(default)]
    pub parent_id: Option<uuid::Uuid>,
    #[serde(default)]
    pub icon: Option<String>,
    #[serde(default)]
    pub icon_color: Option<String>,
}
