//! Quizzes, results and sequences.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::FromRow;

#[derive(Debug, Clone, FromRow, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Quiz {
    pub id: uuid::Uuid,
    pub user_id: String,
    pub template_id: Option<uuid::Uuid>,
    pub title: String,
    pub school_level: String,
    pub questions: serde_json::Value,
    pub user_answers: Option<serde_json::Value>,
    pub is_completed: bool,
    pub time_spent: Option<i32>,
    pub started_at: Option<DateTime<Utc>>,
    pub completed_at: Option<DateTime<Utc>>,
    pub ai_generated_title: Option<String>,
    pub preset: String,
    pub sequence_id: Option<String>,
    pub sequence_order: Option<i32>,
    pub status: Option<String>,
    pub target_grade: Option<f64>,
    pub time_limit: Option<i32>,
    pub difficulty: Option<String>,
    pub question_types: Option<serde_json::Value>,
    pub subject: Option<String>,
    pub has_documents: bool,
    pub source_documents: Option<serde_json::Value>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, FromRow, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QuizResult {
    pub id: uuid::Uuid,
    pub quiz_id: uuid::Uuid,
    pub total_score: f64,
    pub max_score: f64,
    pub percentage: f64,
    pub adapted_grade: f64,
    pub grade_scale: String,
    pub detailed_scoring: serde_json::Value,
    pub ai_correction: serde_json::Value,
    pub recommendations: serde_json::Value,
    pub strengths: serde_json::Value,
    pub weaknesses: serde_json::Value,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, FromRow, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QuizSequence {
    pub id: String,
    pub user_id: String,
    pub preset: String,
    pub is_completed: bool,
    pub current_subject_index: i32,
    pub total_subjects: i32,
    pub subjects: serde_json::Value,
    pub subject_results: serde_json::Value,
    pub global_score: Option<f64>,
    pub global_max_score: Option<f64>,
    pub workspace_ids: Vec<uuid::Uuid>,
    pub metadata: serde_json::Value,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, FromRow, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QuizTemplate {
    pub id: uuid::Uuid,
    pub user_id: String,
    pub title: String,
    pub description: Option<String>,
    pub school_level: String,
    pub question_count: i32,
    pub question_types: Vec<String>,
    pub workspace_ids: Vec<uuid::Uuid>,
    pub parameters: serde_json::Value,
    pub is_public: bool,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, FromRow, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UserQuizPreferences {
    pub id: uuid::Uuid,
    pub user_id: String,
    pub school_level: String,
    pub question_types: Vec<String>,
    pub default_question_count: i32,
    pub target_grade: Option<f64>,
    pub preferred_workspace: Option<uuid::Uuid>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

/// A quiz question as stored in `quizzes.questions` (JSON).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QuizQuestion {
    pub id: String,
    pub question: String,
    #[serde(rename = "type", default)]
    pub question_type: String,
    #[serde(default)]
    pub options: Vec<String>,
    #[serde(default)]
    pub correct_answer: serde_json::Value,
    #[serde(default)]
    pub explanation: Option<String>,
    #[serde(default)]
    pub difficulty: Option<String>,
    #[serde(default)]
    pub points: Option<f64>,
}
