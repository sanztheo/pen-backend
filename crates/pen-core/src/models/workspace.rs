//! Workspaces, members, projects.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::FromRow;

#[derive(Debug, Clone, FromRow, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Workspace {
    pub id: uuid::Uuid,
    pub name: String,
    pub description: Option<String>,
    pub color: Option<String>,
    pub owner_id: String,
    pub is_archived: bool,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    pub last_activity_at: DateTime<Utc>,
}

#[derive(Debug, Clone, FromRow, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceMember {
    pub id: uuid::Uuid,
    pub workspace_id: uuid::Uuid,
    pub user_id: String,
    pub role: String,
    pub permissions: serde_json::Value,
    pub invited_by: Option<String>,
    pub invited_at: DateTime<Utc>,
    pub joined_at: Option<DateTime<Utc>>,
    pub is_active: bool,
}

#[derive(Debug, Clone, FromRow, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Project {
    pub id: uuid::Uuid,
    pub workspace_id: uuid::Uuid,
    pub name: String,
    pub description: Option<String>,
    pub created_by: String,
    pub is_archived: bool,
    pub archived_at: Option<DateTime<Utc>>,
    pub archived_root_id: Option<uuid::Uuid>,
    pub archived_root_type: Option<String>,
    pub archived_position: Option<i32>,
    pub parent_id: Option<uuid::Uuid>,
    pub position: i32,
    pub is_pinned: bool,
    pub settings: serde_json::Value,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    pub last_activity_at: DateTime<Utc>,
}

#[derive(Debug, Clone, FromRow, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ActivityLog {
    pub id: uuid::Uuid,
    pub user_id: String,
    pub workspace_id: Option<uuid::Uuid>,
    pub project_id: Option<uuid::Uuid>,
    pub page_id: Option<uuid::Uuid>,
    pub action: String,
    pub entity_type: String,
    pub entity_id: String,
    pub details: serde_json::Value,
    pub created_at: DateTime<Utc>,
}
