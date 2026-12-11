//! Quiz persistence — quizzes, results, sequences, preferences, templates.

use anyhow::Result;
use sqlx::PgPool;
use uuid::Uuid;

use crate::models::{Quiz, QuizResult, QuizSequence, QuizTemplate, UserQuizPreferences};

const QUIZ_COLUMNS: &str = "id, user_id, template_id, title, school_level::text AS school_level, questions, user_answers, is_completed, time_spent, started_at, completed_at, ai_generated_title, preset::text AS preset, sequence_id, sequence_order, status, target_grade, time_limit, difficulty, question_types, subject, has_documents, source_documents, created_at, updated_at";

#[allow(clippy::too_many_arguments)]
pub async fn create_quiz(
    pool: &PgPool,
    user_id: &str,
    title: &str,
    school_level: &str,
    questions: &serde_json::Value,
    preset: &str,
    question_types: Option<&serde_json::Value>,
    target_grade: Option<f64>,
    time_limit: Option<i32>,
    difficulty: Option<&str>,
) -> Result<Quiz> {
    let quiz = sqlx::query_as::<_, Quiz>(&format!(
        r#"
        INSERT INTO quizzes (id, user_id, title, school_level, questions, preset,
                             question_types, target_grade, time_limit, difficulty, status,
                             created_at, updated_at)
        VALUES (gen_random_uuid(), $1, $2, $3::text::"SchoolLevel", $4, $5::text::"QuizPreset", $6, $7, $8, $9, 'ready', now(), now())
        RETURNING {QUIZ_COLUMNS}
        "#
    ))
    .bind(user_id)
    .bind(title)
    .bind(school_level)
    .bind(questions)
    .bind(preset)
    .bind(question_types)
    .bind(target_grade)
    .bind(time_limit)
    .bind(difficulty)
    .fetch_one(pool)
    .await?;
    Ok(quiz)
}

pub async fn get_quiz(pool: &PgPool, id: Uuid) -> Result<Option<Quiz>> {
    let quiz = sqlx::query_as::<_, Quiz>(&format!("SELECT {QUIZ_COLUMNS} FROM quizzes WHERE id = $1"))
        .bind(id)
        .fetch_optional(pool)
        .await?;
    Ok(quiz)
}

pub async fn list_quizzes(pool: &PgPool, user_id: &str, limit: i64) -> Result<Vec<Quiz>> {
    let quizzes = sqlx::query_as::<_, Quiz>(&format!(
        "SELECT {QUIZ_COLUMNS} FROM quizzes WHERE user_id = $1 ORDER BY created_at DESC LIMIT $2"
    ))
    .bind(user_id)
    .bind(limit)
    .fetch_all(pool)
    .await?;
    Ok(quizzes)
}

pub async fn save_answers(
    pool: &PgPool,
    id: Uuid,
    user_answers: &serde_json::Value,
    is_completed: bool,
    time_spent: Option<i32>,
) -> Result<Quiz> {
    let quiz = sqlx::query_as::<_, Quiz>(&format!(
        r#"
        UPDATE quizzes SET
            user_answers = $2,
            is_completed = $3,
            time_spent = COALESCE($4, time_spent),
            started_at = COALESCE(started_at, now()),
            completed_at = CASE WHEN $3 THEN now() ELSE completed_at END,
            updated_at = now()
        WHERE id = $1
        RETURNING {QUIZ_COLUMNS}
        "#
    ))
    .bind(id)
    .bind(user_answers)
    .bind(is_completed)
    .bind(time_spent)
    .fetch_one(pool)
    .await?;
    Ok(quiz)
}

pub async fn set_status(pool: &PgPool, id: Uuid, status: &str) -> Result<()> {
    sqlx::query("UPDATE quizzes SET status = $2, updated_at = now() WHERE id = $1")
        .bind(id)
        .bind(status)
        .execute(pool)
        .await?;
    Ok(())
}

pub async fn delete_quiz(pool: &PgPool, id: Uuid) -> Result<()> {
    sqlx::query("DELETE FROM quizzes WHERE id = $1")
        .bind(id)
        .execute(pool)
        .await?;
    Ok(())
}

/// Bump the custom-quizzes usage counter (plan quota enforcement).
pub async fn increment_custom_quizzes(pool: &PgPool, user_id: &str) -> Result<()> {
    sqlx::query(
        "UPDATE user_limits SET custom_quizzes_used = custom_quizzes_used + 1 WHERE user_id = $1",
    )
    .bind(user_id)
    .execute(pool)
    .await?;
    Ok(())
}

#[allow(clippy::too_many_arguments)]
pub async fn upsert_result(
    pool: &PgPool,
    quiz_id: Uuid,
    total_score: f64,
    max_score: f64,
    percentage: f64,
    adapted_grade: f64,
    grade_scale: &str,
    detailed_scoring: &serde_json::Value,
    ai_correction: &serde_json::Value,
    recommendations: &serde_json::Value,
    strengths: &serde_json::Value,
    weaknesses: &serde_json::Value,
) -> Result<QuizResult> {
    let result = sqlx::query_as::<_, QuizResult>(
        r#"
        INSERT INTO quiz_results (id, quiz_id, total_score, max_score, percentage, adapted_grade,
                                  grade_scale, detailed_scoring, ai_correction, recommendations,
                                  strengths, weaknesses, created_at)
        VALUES (gen_random_uuid(), $1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, now())
        ON CONFLICT (quiz_id) DO UPDATE SET
            total_score = EXCLUDED.total_score, max_score = EXCLUDED.max_score,
            percentage = EXCLUDED.percentage, adapted_grade = EXCLUDED.adapted_grade,
            detailed_scoring = EXCLUDED.detailed_scoring, ai_correction = EXCLUDED.ai_correction,
            recommendations = EXCLUDED.recommendations, strengths = EXCLUDED.strengths,
            weaknesses = EXCLUDED.weaknesses
        RETURNING id, quiz_id, total_score, max_score, percentage, adapted_grade, grade_scale,
                  detailed_scoring, ai_correction, recommendations, strengths, weaknesses, created_at
        "#,
    )
    .bind(quiz_id)
    .bind(total_score)
    .bind(max_score)
    .bind(percentage)
    .bind(adapted_grade)
    .bind(grade_scale)
    .bind(detailed_scoring)
    .bind(ai_correction)
    .bind(recommendations)
    .bind(strengths)
    .bind(weaknesses)
    .fetch_one(pool)
    .await?;
    Ok(result)
}

pub async fn get_result(pool: &PgPool, quiz_id: Uuid) -> Result<Option<QuizResult>> {
    let result = sqlx::query_as::<_, QuizResult>(
        r#"SELECT id, quiz_id, total_score, max_score, percentage, adapted_grade, grade_scale,
                  detailed_scoring, ai_correction, recommendations, strengths, weaknesses, created_at
           FROM quiz_results WHERE quiz_id = $1"#,
    )
    .bind(quiz_id)
    .fetch_optional(pool)
    .await?;
    Ok(result)
}

const SEQ_COLUMNS: &str = "id, user_id, preset::text AS preset, is_completed, current_subject_index, total_subjects, subjects, subject_results, global_score, global_max_score, workspace_ids, metadata, created_at, updated_at";

pub async fn create_sequence(
    pool: &PgPool,
    user_id: &str,
    preset: &str,
    total_subjects: i32,
    subjects: &serde_json::Value,
    workspace_ids: &[Uuid],
    metadata: &serde_json::Value,
) -> Result<QuizSequence> {
    let seq = sqlx::query_as::<_, QuizSequence>(&format!(
        r#"
        INSERT INTO quiz_sequences (id, user_id, preset, total_subjects, subjects, subject_results,
                                    workspace_ids, metadata, created_at, updated_at)
        VALUES ($1, $2, $3::text::"QuizPreset", $4, $5, '{{}}', $6, $7, now(), now())
        RETURNING {SEQ_COLUMNS}
        "#
    ))
    .bind(uuid::Uuid::new_v4().to_string())
    .bind(user_id)
    .bind(preset)
    .bind(total_subjects)
    .bind(subjects)
    .bind(workspace_ids)
    .bind(metadata)
    .fetch_one(pool)
    .await?;
    Ok(seq)
}

pub async fn get_sequence(pool: &PgPool, id: &str) -> Result<Option<QuizSequence>> {
    let seq = sqlx::query_as::<_, QuizSequence>(&format!(
        "SELECT {SEQ_COLUMNS} FROM quiz_sequences WHERE id = $1"
    ))
    .bind(id)
    .fetch_optional(pool)
    .await?;
    Ok(seq)
}

pub async fn list_sequences(pool: &PgPool, user_id: &str) -> Result<Vec<QuizSequence>> {
    let list = sqlx::query_as::<_, QuizSequence>(&format!(
        "SELECT {SEQ_COLUMNS} FROM quiz_sequences WHERE user_id = $1 ORDER BY created_at DESC"
    ))
    .bind(user_id)
    .fetch_all(pool)
    .await?;
    Ok(list)
}

pub async fn update_sequence_progress(
    pool: &PgPool,
    id: &str,
    current_subject_index: i32,
    subject_results: &serde_json::Value,
    global_score: Option<f64>,
    global_max_score: Option<f64>,
    is_completed: bool,
) -> Result<QuizSequence> {
    let seq = sqlx::query_as::<_, QuizSequence>(&format!(
        r#"
        UPDATE quiz_sequences SET
            current_subject_index = $2, subject_results = $3, global_score = $4,
            global_max_score = $5, is_completed = $6, updated_at = now()
        WHERE id = $1
        RETURNING {SEQ_COLUMNS}
        "#
    ))
    .bind(id)
    .bind(current_subject_index)
    .bind(subject_results)
    .bind(global_score)
    .bind(global_max_score)
    .bind(is_completed)
    .fetch_one(pool)
    .await?;
    Ok(seq)
}

pub async fn get_preferences(pool: &PgPool, user_id: &str) -> Result<Option<UserQuizPreferences>> {
    let prefs = sqlx::query_as::<_, UserQuizPreferences>(
        r#"SELECT id, user_id, school_level::text AS school_level, question_types::text[] AS question_types,
                  default_question_count, target_grade,
                  preferred_workspace, created_at, updated_at
           FROM user_quiz_preferences WHERE user_id = $1"#,
    )
    .bind(user_id)
    .fetch_optional(pool)
    .await?;
    Ok(prefs)
}

pub async fn upsert_preferences(
    pool: &PgPool,
    user_id: &str,
    school_level: &str,
    question_types: &[String],
    default_question_count: i32,
    target_grade: Option<f64>,
) -> Result<UserQuizPreferences> {
    let prefs = sqlx::query_as::<_, UserQuizPreferences>(
        r#"
        INSERT INTO user_quiz_preferences (id, user_id, school_level, question_types, default_question_count, target_grade, created_at, updated_at)
        VALUES (gen_random_uuid(), $1, $2::text::"SchoolLevel", $3::text[]::"QuestionType"[], $4, $5, now(), now())
        ON CONFLICT (user_id) DO UPDATE SET
            school_level = EXCLUDED.school_level,
            question_types = EXCLUDED.question_types,
            default_question_count = EXCLUDED.default_question_count, target_grade = EXCLUDED.target_grade,
            updated_at = now()
        RETURNING id, user_id, school_level::text AS school_level, question_types::text[] AS question_types,
                  default_question_count, target_grade,
                  preferred_workspace, created_at, updated_at
        "#,
    )
    .bind(user_id)
    .bind(school_level)
    .bind(question_types)
    .bind(default_question_count)
    .bind(target_grade)
    .fetch_one(pool)
    .await?;
    Ok(prefs)
}

const TEMPLATE_COLUMNS: &str = "id, user_id, title, description, school_level::text AS school_level, question_count, question_types::text[] AS question_types, workspace_ids, parameters, is_public, created_at, updated_at";

pub async fn list_templates(pool: &PgPool, user_id: &str) -> Result<Vec<QuizTemplate>> {
    let list = sqlx::query_as::<_, QuizTemplate>(&format!(
        "SELECT {TEMPLATE_COLUMNS} FROM quiz_templates WHERE user_id = $1 ORDER BY created_at DESC"
    ))
    .bind(user_id)
    .fetch_all(pool)
    .await?;
    Ok(list)
}

pub async fn create_template(
    pool: &PgPool,
    user_id: &str,
    title: &str,
    description: Option<&str>,
    school_level: &str,
    question_count: i32,
    question_types: &[String],
    workspace_ids: &[Uuid],
    parameters: &serde_json::Value,
) -> Result<QuizTemplate> {
    let tpl = sqlx::query_as::<_, QuizTemplate>(&format!(
        r#"
        INSERT INTO quiz_templates (id, user_id, title, description, school_level, question_count,
                                    question_types, workspace_ids, parameters, is_public, created_at, updated_at)
        VALUES (gen_random_uuid(), $1, $2, $3, $4::text::"SchoolLevel", $5, $6::text[]::"QuestionType"[], $7, $8, false, now(), now())
        RETURNING {TEMPLATE_COLUMNS}
        "#
    ))
    .bind(user_id)
    .bind(title)
    .bind(description)
    .bind(school_level)
    .bind(question_count)
    .bind(question_types)
    .bind(workspace_ids)
    .bind(parameters)
    .fetch_one(pool)
    .await?;
    Ok(tpl)
}
