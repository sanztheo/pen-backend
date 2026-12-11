//! Streaming completions with multi-provider failover.
//!
//! Port of the AI-stream middleware (`src/middlewares/modelFallback.ts`) and
//! the resumable SSE plumbing: emits Vercel AI SDK UI-message-stream frames
//! (`start`, `text-start/delta/end`, `finish`, `data: [DONE]`) so the existing
//! frontend transports keep working unchanged.

use std::time::Duration;

use async_stream::stream;
use futures::StreamExt;
use serde_json::{json, Value};
use tokio_stream::Stream;

use super::models::SelectableModel;
use super::providers::{
    extract_delta, extract_usage, is_stream_done, CompletionParams, ProviderRegistry, SseStyle,
};
use crate::utils::estimate_tokens;

const PROVIDER_TIMEOUT: Duration = Duration::from_secs(120);
const MAX_FAILOVER_MODELS: usize = 3;

/// A client-bound SSE frame (already formatted `data: …\n\n`).
pub type ClientFrame = String;

/// Build the fallback chain: requested model first, then eco defaults whose
/// providers are configured (port of `modelFallback.ts`).
pub fn fallback_chain(
    registry: &ProviderRegistry,
    requested: SelectableModel,
    all: &[SelectableModel],
) -> Vec<SelectableModel> {
    let mut chain = vec![requested.clone()];
    for m in all {
        if chain.len() >= MAX_FAILOVER_MODELS {
            break;
        }
        if m.id != requested.id && registry.available(m.provider) {
            chain.push(m.clone());
        }
    }
    chain
}

/// Stream a chat completion as AI SDK UI-message-stream SSE frames.
///
/// Failover: if a provider errors before any text delta was emitted, the next
/// model in the chain takes over (credits stay billed once — refund is the
/// caller's decision).
pub fn chat_completion_stream(
    http: reqwest::Client,
    registry: ProviderRegistry,
    chain: Vec<SelectableModel>,
    mut params: CompletionParams,
    message_id: String,
) -> impl Stream<Item = ClientFrame> {
    stream! {
        let mut sent_start = false;
        let mut emitted_any = false;
        let mut usage: Option<(u64, u64)> = None;

        for model in chain {
            params.model = model.clone();

            let Some(request) = registry.build_request(&params) else {
                tracing::warn!(provider = model.provider.as_str(), "[AI] no API key configured, trying next");
                continue;
            };

            let resp = http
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
                .json(&request.body)
                .timeout(PROVIDER_TIMEOUT)
                .send()
                .await;

            let resp = match resp {
                Ok(r) if r.status().is_success() => r,
                Ok(r) => {
                    let status = r.status();
                    let body = r.text().await.unwrap_or_default();
                    tracing::warn!(model = %model.id, %status, "[AI] provider error, trying next");
                    let _ = body;
                    continue;
                }
                Err(e) => {
                    tracing::warn!(model = %model.id, error = %e, "[AI] provider request failed, trying next");
                    continue;
                }
            };

            if !sent_start {
                sent_start = true;
                yield format!("data: {}\n\n", json!({"type": "start", "messageId": message_id, "messageMetadata": {"model": model.id}}));
                yield "data: {\"type\":\"text-start\",\"id\":\"text-0\"}\n\n".to_string();
            }

            let mut buf = String::new();
            let mut stream = resp.bytes_stream();
            let mut text_open = true;
            let mut reasoning_open = false;

            'provider: loop {
                let chunk = tokio::time::timeout(PROVIDER_TIMEOUT, stream.next()).await;
                let chunk = match chunk {
                    Ok(Some(Ok(c))) => c,
                    Ok(Some(Err(e))) => {
                        tracing::warn!(model = %model.id, error = %e, "[AI] stream error mid-flight");
                        break 'provider;
                    }
                    Ok(None) => break 'provider,
                    Err(_) => {
                        tracing::warn!(model = %model.id, "[AI] stream read timeout");
                        break 'provider;
                    }
                };
                buf.push_str(&String::from_utf8_lossy(&chunk));

                while let Some(pos) = buf.find("\n\n") {
                    let frame: String = buf.drain(..pos + 2).collect();
                    for line in frame.lines() {
                        let Some(data) = line.strip_prefix("data: ") else { continue };
                        let data = data.trim();
                        if data == "[DONE]" {
                            break 'provider;
                        }
                        let Ok(payload) = serde_json::from_str::<Value>(data) else { continue };

                        if let Some(delta) = extract_delta(request.sse_style, &payload) {
                            if !delta.is_empty() {
                                emitted_any = true;
                                if reasoning_open {
                                    reasoning_open = false;
                                    yield "data: {\"type\":\"reasoning-end\",\"id\":\"reasoning-0\"}\n\n".to_string();
                                    if !text_open {
                                        text_open = true;
                                        yield "data: {\"type\":\"text-start\",\"id\":\"text-0\"}\n\n".to_string();
                                    }
                                }
                                yield format!("data: {}\n\n", json!({"type": "text-delta", "id": "text-0", "delta": delta}));
                            }
                        }

                        // Reasoning/thinking deltas (when providers stream them).
                        if let Some(thinking) = payload["delta"]["thinking"].as_str()
                            .or_else(|| payload["delta"]["reasoning_content"].as_str())
                        {
                            if !thinking.is_empty() {
                                emitted_any = true;
                                if !reasoning_open {
                                    reasoning_open = true;
                                    if text_open {
                                        text_open = false;
                                        yield "data: {\"type\":\"text-end\",\"id\":\"text-0\"}\n\n".to_string();
                                    }
                                    yield "data: {\"type\":\"reasoning-start\",\"id\":\"reasoning-0\"}\n\n".to_string();
                                }
                                yield format!("data: {}\n\n", json!({"type": "reasoning-delta", "id": "reasoning-0", "delta": thinking}));
                            }
                        }

                        if let Some(u) = extract_usage(request.sse_style, &payload) {
                            usage = Some(u);
                        }
                        if is_stream_done(request.sse_style, &payload) {
                            break 'provider;
                        }
                    }
                }
            }

            if reasoning_open {
                yield "data: {\"type\":\"reasoning-end\",\"id\":\"reasoning-0\"}\n\n".to_string();
            }
            if text_open {
                yield "data: {\"type\":\"text-end\",\"id\":\"text-0\"}\n\n".to_string();
            }

            if usage.is_none() {
                // Estimate from what we know when providers stay silent.
                usage = Some((params.system.as_deref().map(estimate_tokens).unwrap_or(0) as u64, 0));
            }
            yield format!("data: {}\n\n", json!({
                "type": "finish",
                "usage": {"inputTokens": usage.map(|u| u.0).unwrap_or(0), "outputTokens": usage.map(|u| u.1).unwrap_or(0)},
            }));
            yield "data: [DONE]\n\n".to_string();
            return;
        }

        if !emitted_any {
            // Every provider failed.
            yield format!("data: {}\n\n", json!({
                "type": "error",
                "errorText": "Tous les fournisseurs IA sont indisponibles. Réessayez plus tard.",
            }));
            yield "data: [DONE]\n\n".to_string();
        }
    }
}
