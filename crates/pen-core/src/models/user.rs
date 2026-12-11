//! Users, limits and credit transactions.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::FromRow;

#[derive(Debug, Clone, FromRow, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct User {
    pub id: String,
    pub email: String,
    #[serde(default)]
    pub first_name: String,
    #[serde(default)]
    pub last_name: String,
    pub avatar_url: Option<String>,
    pub is_active: bool,
    pub is_admin: bool,
    pub autocompletion_enabled: bool,
    pub onboarding_completed: bool,
    pub settings: serde_json::Value,
    pub beta_status: String,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    pub last_login_at: Option<DateTime<Utc>>,
}

/// `user_limits` — plan quotas. `-1` means unlimited.
#[derive(Debug, Clone, FromRow, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UserLimits {
    pub user_id: String,
    pub ai_credits_used: f64,
    pub ai_credits_limit: f64,
    pub workspaces_used: i32,
    pub workspaces_limit: i32,
    pub projects_used: i32,
    pub projects_limit: i32,
    pub custom_quizzes_used: i32,
    pub custom_quizzes_limit: i32,
    pub preset_sequences_used: i32,
    pub preset_sequences_limit: i32,
    pub pages_limit: i32,
    pub pages_used: i32,
    pub advanced_quizzes_used: i32,
    pub advanced_quizzes_limit: i32,
    pub questions_per_quiz_limit: i32,
    pub pages_selection_limit: i32,
    pub last_reset_at: DateTime<Utc>,
    pub reset_type: String,
}

impl UserLimits {
    pub fn remaining_ai_credits(&self) -> f64 {
        if self.ai_credits_limit < 0.0 {
            -1.0
        } else {
            (self.ai_credits_limit - self.ai_credits_used).max(0.0)
        }
    }
}

/// Append-only credit audit trail (PRE-MORTEM #6).
#[derive(Debug, Clone, FromRow, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreditTransaction {
    pub id: String,
    pub user_id: String,
    #[serde(rename = "type")]
    pub tx_type: String,
    pub amount: f64,
    pub action: String,
    pub reason: Option<String>,
    pub correlation_id: Option<String>,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, FromRow, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageRecord {
    pub id: uuid::Uuid,
    pub user_id: String,
    pub resource_type: String,
    pub action: String,
    pub quantity: i32,
    pub created_at: DateTime<Utc>,
}

/// The authenticated principal attached to every request.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AuthUser {
    pub id: String,
    pub email: String,
    #[serde(default)]
    pub is_admin: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub first_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub avatar: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub language: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub theme: Option<String>,
}

#[derive(Debug, Clone, FromRow, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AdminNote {
    pub id: uuid::Uuid,
    pub user_id: String,
    pub admin_id: String,
    pub content: String,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, FromRow, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeletionAuditLog {
    pub id: uuid::Uuid,
    pub workspace_id: uuid::Uuid,
    pub user_id: Option<String>,
    pub action: String,
    pub root_ids: Vec<uuid::Uuid>,
    pub descendant_ids: Vec<uuid::Uuid>,
    pub total_count: i32,
    pub created_at: DateTime<Utc>,
}
