//! AI chat routes (`/api/ai/chat`, `/api/chat` alias) — SSE streaming with
//! multi-provider failover, credits enforcement and conversation persistence.

use axum::extract::State;
use axum::extension::Extension;
use axum::response::sse::{Event, Sse};
use axum::Json;
use futures::stream::Stream;
use serde_json::{json, Value};

use pen_core::ai::models::{default_eco_model, selectable_models, SelectableModel};
use pen_core::ai::providers::{ChatMessage, CompletionParams};
use pen_core::ai::stream::{chat_completion_stream, fallback_chain};
use pen_core::credits::{CreditsDenied, CreditsEnforcer};
use pen_core::db::conversations as conv_db;
use pen_core::error::ApiError;
use pen_core::models::{AuthUser, ChatRequest};

use crate::state::AppState;

/// POST /api/ai/chat — Vercel AI SDK transport endpoint.
pub async fn chat(
    State(state): State<AppState>,
    Extension(user): Extension<AuthUser>,
    Json(req): Json<ChatRequest>,
) -> Result<Sse<impl Stream<Item = Result<Event, std::convert::Infallible>>>, ApiError> {
    stream_chat(state, user, req, 1.0, "ai_chat").await
}

/// POST /api/chat — BlockNote AI alias (same behaviour).
pub async fn chat_alias(
    State(state): State<AppState>,
    Extension(user): Extension<AuthUser>,
    Json(req): Json<ChatRequest>,
) -> Result<Sse<impl Stream<Item = Result<Event, std::convert::Infallible>>>, ApiError> {
    stream_chat(state, user, req, 1.0, "openai_proxy").await
}

async fn stream_chat(
    state: AppState,
    user: AuthUser,
    req: ChatRequest,
    base_cost: f64,
    action: &str,
) -> Result<Sse<impl Stream<Item = Result<Event, std::convert::Infallible>>>, ApiError> {
    if req.messages.is_empty() {
        return Err(ApiError::bad_request("EMPTY_MESSAGES", "Aucun message"));
    }

    // ── Credits: strict model gating (PRE-MORTEM #7) + deduction ──────────
    let model_selection = req
        .model_selection
        .as_deref()
        .or(req.model_id.as_deref());
    let decision = pen_core::credits::resolve_cost(
        &state.db().main,
        &user.id,
        base_cost,
        action,
        model_selection,
    )
    .await
    .map_err(ApiError::internal)?;

    let decision = match decision {
        Ok(d) => d,
        Err(body) => {
            let status = if body["error"] == "MODEL_NOT_IN_PLAN" {
                ApiError::forbidden("MODEL_NOT_IN_PLAN", "Modèle non inclus dans votre plan")
            } else {
                ApiError::bad_request("INVALID_MODEL_SELECTION", "Modèle inconnu")
            };
            let _ = body;
            return Err(status);
        }
    };

    let enforcer = CreditsEnforcer {
        pool: &state.db().main,
        redis: state.redis(),
    };
    let deduction = match enforcer.enforce(&user.id, &decision).await {
        Ok(d) => d,
        Err(CreditsDenied::DailyLimit {
            remaining,
            daily_limit,
        }) => {
            return Err(ApiError::rate_limited(
                "DAILY_MODEL_LIMIT",
                format!(
                    "Limite quotidienne pour les modèles premium atteinte. {remaining} crédits restants aujourd'hui."
                ),
                Some(60 * 60 * 12),
            ));
        }
        Err(CreditsDenied::Quota(outcome)) => {
            return Err(ApiError::forbidden("CREDITS_DEDUCTION_FAILED", outcome.message));
        }
    };

    // ── Model chain: requested model or default eco for Free users ───────
    let requested: SelectableModel = decision
        .model
        .clone()
        .unwrap_or_else(default_eco_model);
    let chain = fallback_chain(&state.inner.ai, requested, &selectable_models());

    // ── Messages → provider shape ────────────────────────────────────────
    let mut system: Option<String> = None;
    let mut messages: Vec<ChatMessage> = Vec::new();
    for m in &req.messages {
        let text = extract_text(&m.content);
        if m.role == "system" {
            system = Some(text);
        } else {
            messages.push(ChatMessage {
                role: m.role.clone(),
                text,
            });
        }
    }
    let params = CompletionParams {
        model: chain[0].clone(),
        system,
        messages,
        max_tokens: None,
        temperature: None,
    };

    // ── Conversation bookkeeping (chat tokens persisted as they arrive) ──
    let conversation_id = match req.conversation_id {
        Some(id) => {
            let conv = conv_db::get(&state.db().main, id)
                .await
                .map_err(ApiError::internal)?;
            match conv {
                Some(c) if c.user_id == user.id => Some(id),
                _ => None,
            }
        }
        None => None,
    };
    let conversation_id = match conversation_id {
        Some(id) => id,
        None => {
            let title = req
                .messages
                .iter()
                .rev()
                .find(|m| m.role == "user")
                .map(|m| extract_text(&m.content).chars().take(50).collect::<String>())
                .unwrap_or_else(|| "Conversation".into());
            conv_db::create(
                &state.db().main,
                &user.id,
                req.workspace_id,
                &pen_core::utils::sanitize_text(&title, 255),
                None,
            )
            .await
            .map_err(ApiError::internal)?
            .id
        }
    };

    // Persist the user message.
    let last_user_text = req
        .messages
        .iter()
        .rev()
        .find(|m| m.role == "user")
        .map(|m| extract_text(&m.content))
        .unwrap_or_default();
    let _ = conv_db::add_message(
        &state.db().main,
        conversation_id,
        "USER",
        &last_user_text,
        &conv_db::MessageExtra {
            mode: req.mode.as_deref(),
            credits_used: Some(decision.cost),
            ..Default::default()
        },
    )
    .await;

    // ── Stream the completion (AI SDK UI message stream framing) ─────────
    let state_for_persist = state.clone();
    let user_id = user.id.clone();
    let cost = decision.cost;
    let action = action.to_string();
    let message_id = format!("msg_{}", uuid::Uuid::new_v4());
    let frames = chat_completion_stream(
        state.inner.http.clone(),
        state.inner.ai.clone(),
        chain,
        params,
        message_id,
    );

    // Wrap frames: collect assistant text for persistence when done.
    let (tx, rx) = tokio::sync::mpsc::channel::<String>(64);
    tokio::spawn(async move {
        use futures::StreamExt;
        let mut collected = String::new();
        futures::pin_mut!(frames);
        while let Some(frame) = frames.next().await {
            if frame.contains("text-delta") {
                if let Ok(v) = serde_json::from_str::<Value>(frame.trim_start_matches("data: ").trim()) {
                    if let Some(delta) = v["delta"].as_str() {
                        collected.push_str(delta);
                    }
                }
            }
            if tx.send(frame).await.is_err() {
                break;
            }
        }
        if !collected.is_empty() {
            let _ = conv_db::add_message(
                &state_for_persist.db().main,
                conversation_id,
                "ASSISTANT",
                &collected,
                &conv_db::MessageExtra {
                    credits_used: Some(cost),
                    ..Default::default()
                },
            )
            .await;
        }
        let _ = conv_db::set_active_stream(&state_for_persist.db().main, conversation_id, None, "COMPLETED").await;
        let _ = (user_id, action);
    });

    let stream = futures::stream::unfold(rx, |mut rx| async move {
        rx.recv().await.map(|frame| {
            (
                Ok::<_, std::convert::Infallible>(Event::default().data(
                    frame.trim_start_matches("data: ").trim_end_matches("\n\n"),
                )),
                rx,
            )
        })
    });

    let _ = deduction;
    let _ = conv_db::set_active_stream(&state.db().main, conversation_id, Some(&uuid::Uuid::new_v4().to_string()), "STREAMING").await;
    Ok(Sse::new(stream))
}

fn extract_text(content: &Value) -> String {
    match content {
        Value::String(s) => s.clone(),
        Value::Array(parts) => parts
            .iter()
            .filter_map(|p| {
                p["text"]
                    .as_str()
                    .or_else(|| p.as_str())
                    .map(String::from)
            })
            .collect::<Vec<_>>()
            .join(""),
        other => other.to_string(),
    }
}

/// GET /api/ai/models — model selector catalog (filtered by plan).
pub async fn list_models(State(state): State<AppState>, Extension(user): Extension<AuthUser>) -> Json<Value> {
    let plan = pen_core::db::billing::get_subscription_by_user(&state.db().main, &user.id)
        .await
        .ok()
        .flatten()
        .map(|s| pen_core::config::SubscriptionPlan::parse(&s.plan))
        .unwrap_or(pen_core::config::SubscriptionPlan::FreeUser);
    let models: Vec<Value> = pen_core::ai::models::models_for_plan(plan)
        .into_iter()
        .map(|m| serde_json::to_value(m).unwrap_or(Value::Null))
        .collect();
    Json(json!({ "models": models }))
}

/// GET /api/assistant/wikipedia/search?q=…
pub async fn wikipedia_search(
    State(state): State<AppState>,
    Extension(_user): Extension<AuthUser>,
    axum::extract::Query(q): axum::extract::Query<std::collections::HashMap<String, String>>,
) -> Result<Json<Value>, ApiError> {
    let query = q.get("q").cloned().unwrap_or_default();
    if query.trim().is_empty() {
        return Err(ApiError::bad_request("EMPTY_QUERY", "Requête vide"));
    }
    let resp = state
        .inner
        .http
        .get("https://fr.wikipedia.org/w/api.php")
        .query(&[
            ("action", "query"),
            ("list", "search"),
            ("srsearch", &query),
            ("format", "json"),
            ("srlimit", "8"),
        ])
        .send()
        .await
        .map_err(ApiError::internal)?;
    let body: Value = resp.json().await.map_err(ApiError::internal)?;
    Ok(Json(body))
}
