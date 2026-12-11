//! Quiz routes (`/api/quiz/*`) — generation, history, results, sequences.

use axum::extract::{Path, State};
use axum::extension::Extension;
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Value};
use uuid::Uuid;

use pen_core::ai::providers::{ChatMessage, CompletionParams};
use pen_core::ai::models::default_eco_model;
use pen_core::db::quizzes as db;
use pen_core::error::ApiError;
use pen_core::models::{AuthUser, QuizQuestion};

use crate::state::AppState;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GenerateBody {
    pub title: Option<String>,
    pub school_level: Option<String>,
    #[serde(default)]
    pub question_count: Option<i32>,
    #[serde(default)]
    pub question_types: Option<Value>,
    #[serde(default)]
    pub subject: Option<String>,
    #[serde(default)]
    pub difficulty: Option<String>,
    #[serde(default)]
    pub target_grade: Option<f64>,
    #[serde(default)]
    pub source_content: Option<String>,
    #[serde(default)]
    pub model_selection: Option<String>,
}

/// POST /api/quiz/generate — generate a quiz with the AI, enforce quotas.
pub async fn generate(
    State(state): State<AppState>,
    Extension(user): Extension<AuthUser>,
    Json(body): Json<GenerateBody>,
) -> Result<Json<Value>, ApiError> {
    // Quota: custom quizzes per plan.
    let limits = pen_core::db::users::get_or_create_limits(&state.db().main, &user.id)
        .await
        .map_err(ApiError::internal)?;
    if limits.custom_quizzes_limit >= 0 && limits.custom_quizzes_used >= limits.custom_quizzes_limit {
        return Err(ApiError::forbidden(
            "QUIZ_LIMIT_REACHED",
            "Limite de quiz personnalisés atteinte",
        ));
    }

    let count = body
        .question_count
        .unwrap_or(limits.questions_per_quiz_limit)
        .clamp(1, limits.questions_per_quiz_limit.max(1));

    // Credits (quiz generation costs 2x base AI credits).
    let decision = pen_core::credits::resolve_cost(
        &state.db().main,
        &user.id,
        2.0,
        "quiz_generation",
        body.model_selection.as_deref(),
    )
    .await
    .map_err(ApiError::internal)?
    .map_err(|_| ApiError::bad_request("INVALID_MODEL_SELECTION", "Modèle inconnu"))?;

    let enforcer = pen_core::credits::CreditsEnforcer {
        pool: &state.db().main,
        redis: state.redis(),
    };
    enforcer
        .enforce(&user.id, &decision)
        .await
        .map_err(|_| ApiError::forbidden("CREDITS_DEDUCTION_FAILED", "Crédits insuffisants"))?;

    // Build the generation prompt (XML-style, English — CLAUDE.md rule).
    let school_level = body.school_level.as_deref().unwrap_or("LYCEE_TERMINALE");
    let subject = body.subject.as_deref().unwrap_or("general");
    let source = body.source_content.as_deref().unwrap_or("");
    let prompt = format!(
        "Generate a quiz as pure JSON. No markdown, no commentary.\n\
         <quiz>\n  <title>{title}</title>\n  <level>{school_level}</level>\n  \
         <subject>{subject}</subject>\n  <questionCount>{count}</questionCount>\n  \
         <difficulty>{difficulty}</difficulty>\n  <source>{source}</source>\n</quiz>\n\
         Return exactly: {{\"title\": string, \"questions\": [{{\"id\": string, \"question\": string, \
         \"type\": \"MULTIPLE_CHOICE\"|\"TRUE_FALSE\"|\"OPEN_QUESTION\", \"options\": string[], \
         \"correctAnswer\": string, \"explanation\": string, \"difficulty\": string, \"points\": number}}]}}",
        title = body.title.as_deref().unwrap_or("Quiz"),
        difficulty = body.difficulty.as_deref().unwrap_or("medium"),
    );

    let model = decision.model.clone().unwrap_or_else(default_eco_model);
    let params = CompletionParams {
        model,
        system: Some("You are a strict exam question generator.".into()),
        messages: vec![ChatMessage {
            role: "user".into(),
            text: prompt,
        }],
        max_tokens: Some(8192),
        temperature: Some(0.7),
    };

    let request = state
        .inner
        .ai
        .build_request(&params)
        .ok_or_else(|| ApiError::internal(anyhow::anyhow!("no AI provider configured")))?;

    let resp = state
        .inner
        .http
        .post(&request.url)
        .headers({
            let mut h = reqwest::header::HeaderMap::new();
            for (k, v) in &request.headers {
                if let (Ok(name), Ok(val)) = (
                    reqwest::header::HeaderName::from_bytes(k.as_bytes()),
                    reqwest::header::HeaderValue::from_str(v),
                ) {
                    h.insert(name, val);
                }
            }
            h
        })
        .json(&{
            let mut b = request.body.clone();
            b["stream"] = json!(false);
            b
        })
        .send()
        .await
        .map_err(ApiError::internal)?;
    if !resp.status().is_success() {
        return Err(ApiError::internal(anyhow::anyhow!("AI generation failed")));
    }
    let completion: Value = resp.json().await.map_err(ApiError::internal)?;
    let raw = extract_completion_text(&completion);
    let parsed: Value = serde_json::from_str(raw.trim().trim_start_matches("```json").trim_end_matches("```").trim())
        .map_err(|e| ApiError::internal(anyhow::anyhow!("AI returned invalid JSON: {e}")))?;

    let title = parsed["title"]
        .as_str()
        .map(|t| pen_core::utils::sanitize_text(t, 255))
        .filter(|t| !t.is_empty())
        .unwrap_or_else(|| "Quiz généré".to_string());
    let questions = parsed["questions"].clone();

    let quiz = db::create_quiz(
        &state.db().main,
        &user.id,
        &title,
        school_level,
        &questions,
        "NONE",
        body.question_types.as_ref(),
        body.target_grade,
        None,
        body.difficulty.as_deref(),
    )
    .await?;

    // Track usage against the custom-quizzes counter.
    db::increment_custom_quizzes(&state.db().main, &user.id)
        .await
        .map_err(ApiError::internal)?;

    Ok(Json(json!({
        "quiz": quiz,
        "creditsUsed": decision.cost,
    })))
}

fn extract_completion_text(completion: &Value) -> String {
    completion["choices"][0]["message"]["content"]
        .as_str()
        .or_else(|| completion["candidates"][0]["content"]["parts"][0]["text"].as_str())
        .unwrap_or("")
        .to_string()
}

pub async fn history(
    State(state): State<AppState>,
    Extension(user): Extension<AuthUser>,
) -> Result<Json<Value>, ApiError> {
    let quizzes = db::list_quizzes(&state.db().main, &user.id, 50).await?;
    Ok(Json(json!({ "quizzes": quizzes })))
}

pub async fn get(
    State(state): State<AppState>,
    Extension(user): Extension<AuthUser>,
    Path(id): Path<Uuid>,
) -> Result<Json<Value>, ApiError> {
    let quiz = db::get_quiz(&state.db().main, id)
        .await?
        .ok_or_else(|| ApiError::not_found("QUIZ_NOT_FOUND", "Quiz introuvable"))?;
    if quiz.user_id != user.id {
        return Err(ApiError::forbidden("QUIZ_ACCESS_DENIED", "Accès refusé"));
    }
    let result = db::get_result(&state.db().main, id).await?;
    Ok(Json(json!({ "quiz": quiz, "result": result })))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SubmitBody {
    pub answers: Value,
    #[serde(default)]
    pub time_spent: Option<i32>,
}

/// POST /api/quiz/:id/submit — save answers and grade mechanically.
pub async fn submit(
    State(state): State<AppState>,
    Extension(user): Extension<AuthUser>,
    Path(id): Path<Uuid>,
    Json(body): Json<SubmitBody>,
) -> Result<Json<Value>, ApiError> {
    let quiz = db::get_quiz(&state.db().main, id)
        .await?
        .ok_or_else(|| ApiError::not_found("QUIZ_NOT_FOUND", "Quiz introuvable"))?;
    if quiz.user_id != user.id {
        return Err(ApiError::forbidden("QUIZ_ACCESS_DENIED", "Accès refusé"));
    }

    let saved = db::save_answers(&state.db().main, id, &body.answers, true, body.time_spent).await?;
    let graded = grade(&quiz.questions, &body.answers);
    let percentage = if graded.max > 0.0 {
        graded.score / graded.max * 100.0
    } else {
        0.0
    };
    let result = db::upsert_result(
        &state.db().main,
        id,
        graded.score,
        graded.max,
        percentage,
        graded.score, // adapted grade placeholder (AI correction refines it)
        "fr_20",
        &json!({ "correct": graded.correct, "total": graded.total }),
        &json!({}),
        &json!([]),
        &json!([]),
        &json!([]),
    )
    .await?;

    Ok(Json(json!({ "quiz": saved, "result": result })))
}

struct Grading {
    score: f64,
    max: f64,
    correct: i32,
    total: i32,
}

/// Mechanical grading (string comparison). AI correction layers on top later.
fn grade(questions: &Value, answers: &Value) -> Grading {
    let mut score = 0.0;
    let mut max = 0.0;
    let mut correct = 0;
    let mut total = 0;
    if let Some(list) = questions.as_array() {
        for q in list {
            let parsed: QuizQuestion = match serde_json::from_value(q.clone()) {
                Ok(p) => p,
                Err(_) => continue,
            };
            let points = parsed.points.unwrap_or(1.0);
            max += points;
            total += 1;
            let user_answer = answers.get(&parsed.id).and_then(|v| v.as_str()).unwrap_or("");
            let expected = match &parsed.correct_answer {
                Value::String(s) => s.clone(),
                other => other.to_string().trim_matches('"').to_string(),
            };
            if !expected.is_empty() && user_answer.trim() == expected.trim() {
                score += points;
                correct += 1;
            }
        }
    }
    Grading {
        score,
        max,
        correct,
        total,
    }
}

pub async fn complete(
    State(state): State<AppState>,
    Extension(user): Extension<AuthUser>,
    Path(id): Path<Uuid>,
) -> Result<Json<Value>, ApiError> {
    let quiz = db::get_quiz(&state.db().main, id)
        .await?
        .ok_or_else(|| ApiError::not_found("QUIZ_NOT_FOUND", "Quiz introuvable"))?;
    if quiz.user_id != user.id {
        return Err(ApiError::forbidden("QUIZ_ACCESS_DENIED", "Accès refusé"));
    }
    db::set_status(&state.db().main, id, "completed").await?;
    Ok(Json(json!({ "success": true })))
}

pub async fn get_preferences(
    State(state): State<AppState>,
    Extension(user): Extension<AuthUser>,
) -> Result<Json<Value>, ApiError> {
    let prefs = db::get_preferences(&state.db().main, &user.id).await?;
    Ok(Json(json!({ "preferences": prefs })))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PreferencesBody {
    pub school_level: String,
    #[serde(default)]
    pub question_types: Vec<String>,
    #[serde(default = "default_question_count")]
    pub default_question_count: i32,
    #[serde(default)]
    pub target_grade: Option<f64>,
}

fn default_question_count() -> i32 {
    20
}

pub async fn put_preferences(
    State(state): State<AppState>,
    Extension(user): Extension<AuthUser>,
    Json(body): Json<PreferencesBody>,
) -> Result<Json<Value>, ApiError> {
    let prefs = db::upsert_preferences(
        &state.db().main,
        &user.id,
        &body.school_level,
        &body.question_types,
        body.default_question_count,
        body.target_grade,
    )
    .await?;
    Ok(Json(serde_json::to_value(prefs)?))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PresetStartBody {
    pub preset: String,
    #[serde(default)]
    pub workspace_ids: Vec<Uuid>,
}

/// POST /api/quiz/preset/start — start a BAC/BREVET/PARTIELS sequence.
pub async fn preset_start(
    State(state): State<AppState>,
    Extension(user): Extension<AuthUser>,
    Json(body): Json<PresetStartBody>,
) -> Result<Json<Value>, ApiError> {
    let preset = body.preset.to_uppercase();
    if !["BREVET", "BAC", "PARTIELS"].contains(&preset.as_str()) {
        return Err(ApiError::bad_request("INVALID_PRESET", "Preset inconnu"));
    }
    // Subject rosters per preset (port of `services/quiz/presets/*`).
    let subjects: Vec<&str> = match preset.as_str() {
        "BREVET" => vec![
            "FRANCAIS",
            "MATHEMATIQUES",
            "HISTOIRE_GEOGRAPHIE_EMC",
            "SCIENCES",
        ],
        "BAC" => vec![
            "FRANCAIS",
            "PHILOSOPHIE",
            "GRAND_ORAL",
            "MATHEMATIQUES",
        ],
        _ => vec!["MATHEMATIQUES", "SCIENCES"],
    };
    let seq = db::create_sequence(
        &state.db().main,
        &user.id,
        &preset,
        subjects.len() as i32,
        &json!(subjects),
        &body.workspace_ids,
        &json!({ "preset": preset }),
    )
    .await?;
    Ok(Json(serde_json::to_value(seq)?))
}

pub async fn sequence_get(
    State(state): State<AppState>,
    Extension(user): Extension<AuthUser>,
    Path(sequence_id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let seq = load_seq(&state, &user, &sequence_id).await?;
    Ok(Json(serde_json::to_value(seq)?))
}

#[derive(Deserialize)]
pub struct SequenceNextBody {
    #[serde(default)]
    pub workspace_ids: Option<Vec<Uuid>>,
}

/// POST /api/quiz/sequence/:id/next — advance the sequence.
pub async fn sequence_next(
    State(state): State<AppState>,
    Extension(user): Extension<AuthUser>,
    Path(sequence_id): Path<String>,
    Json(_body): Json<SequenceNextBody>,
) -> Result<Json<Value>, ApiError> {
    let seq = load_seq(&state, &user, &sequence_id).await?;
    if seq.is_completed {
        return Err(ApiError::bad_request("SEQUENCE_DONE", "Séquence terminée"));
    }
    let subjects = seq.subjects.as_array().cloned().unwrap_or_default();
    let next_index = seq.current_subject_index + 1;
    let done = next_index as usize >= subjects.len();
    let updated = db::update_sequence_progress(
        &state.db().main,
        &sequence_id,
        next_index,
        &seq.subject_results,
        seq.global_score,
        seq.global_max_score,
        done,
    )
    .await?;
    Ok(Json(serde_json::to_value(updated)?))
}

pub async fn sequence_results(
    State(state): State<AppState>,
    Extension(user): Extension<AuthUser>,
    Path(sequence_id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let seq = load_seq(&state, &user, &sequence_id).await?;
    Ok(Json(json!({
        "globalScore": seq.global_score,
        "globalMaxScore": seq.global_max_score,
        "subjectResults": seq.subject_results,
    })))
}

async fn load_seq(
    state: &AppState,
    user: &AuthUser,
    sequence_id: &str,
) -> Result<pen_core::models::QuizSequence, ApiError> {
    if !pen_core::utils::is_valid_uuid(sequence_id) {
        // Sequence ids are uuid strings; guard before querying.
        return Err(ApiError::bad_request("INVALID_ID", "Identifiant invalide"));
    }
    let seq = db::get_sequence(&state.db().main, sequence_id)
        .await?
        .ok_or_else(|| ApiError::not_found("SEQUENCE_NOT_FOUND", "Séquence introuvable"))?;
    if seq.user_id != user.id {
        return Err(ApiError::forbidden("SEQUENCE_ACCESS_DENIED", "Accès refusé"));
    }
    Ok(seq)
}
