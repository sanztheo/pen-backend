//! AI provider HTTP adapters — port of `src/config/providers.ts` +
//! the Vercel AI SDK provider layer. Three wire shapes cover the six
//! providers: OpenAI-compatible, Anthropic Messages, Google generateContent.

use serde_json::{json, Value};

use super::models::{Provider, SelectableModel};
use crate::config::{AiKeys, Config};

pub const MAX_TOKENS_DEFAULT: u32 = 4096;

#[derive(Debug, Clone)]
pub struct ChatMessage {
    pub role: String,
    pub text: String,
}

#[derive(Debug, Clone)]
pub struct CompletionParams {
    pub model: SelectableModel,
    pub system: Option<String>,
    pub messages: Vec<ChatMessage>,
    pub max_tokens: Option<u32>,
    pub temperature: Option<f64>,
}

#[derive(Debug, Clone)]
pub struct ProviderRequest {
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub body: Value,
    pub sse_style: SseStyle,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SseStyle {
    /// `data: {"choices":[{"delta":{"content":…}}]}` — OpenAI-compatible.
    OpenAi,
    /// `event: content_block_delta` + `data: {…}` — Anthropic.
    Anthropic,
    /// `data: {"candidates":[{"content":{"parts":[{"text":…}]}}]}` — Google.
    Google,
}

#[derive(Clone)]
pub struct ProviderRegistry {
    pub keys: AiKeys,
}

impl ProviderRegistry {
    pub fn from_config(config: &Config) -> Self {
        Self {
            keys: config.ai.clone(),
        }
    }

    /// Is the provider's API key configured?
    pub fn available(&self, provider: Provider) -> bool {
        match provider {
            Provider::Openai => self.keys.openai.is_some(),
            Provider::Google => self.keys.google.is_some(),
            Provider::Anthropic => self.keys.anthropic.is_some(),
            Provider::Deepseek => self.keys.deepseek.is_some(),
            Provider::Moonshot => self.keys.moonshot.is_some(),
            Provider::Xai => self.keys.xai.is_some(),
        }
    }

    fn key_for(&self, provider: Provider) -> Option<&str> {
        match provider {
            Provider::Openai => self.keys.openai.as_deref(),
            Provider::Google => self.keys.google.as_deref(),
            Provider::Anthropic => self.keys.anthropic.as_deref(),
            Provider::Deepseek => self.keys.deepseek.as_deref(),
            Provider::Moonshot => self.keys.moonshot.as_deref(),
            Provider::Xai => self.keys.xai.as_deref(),
        }
    }

    /// Build the wire request for a completion.
    pub fn build_request(&self, params: &CompletionParams) -> Option<ProviderRequest> {
        let provider = params.model.provider;
        let key = self.key_for(provider)?;
        match provider {
            Provider::Anthropic => Some(self.anthropic_request(params, key)),
            Provider::Google => Some(self.google_request(params, key)),
            _ => Some(self.openai_compatible_request(params, provider, key)),
        }
    }

    fn openai_compatible_request(
        &self,
        params: &CompletionParams,
        provider: Provider,
        key: &str,
    ) -> ProviderRequest {
        let base = match provider {
            Provider::Deepseek => "https://api.deepseek.com/v1",
            Provider::Xai => "https://api.x.ai/v1",
            Provider::Moonshot => "https://api.moonshot.ai/v1",
            _ => "https://api.openai.com/v1",
        };

        let mut msgs: Vec<Value> = Vec::new();
        if let Some(system) = &params.system {
            msgs.push(json!({"role": "system", "content": system}));
        }
        for m in &params.messages {
            msgs.push(json!({"role": m.role, "content": m.text}));
        }

        let mut body = json!({
            "model": params.model.model_id,
            "messages": msgs,
            "stream": true,
            "stream_options": {"include_usage": true},
            "max_tokens": params.max_tokens.unwrap_or(MAX_TOKENS_DEFAULT),
        });
        if let Some(t) = params.temperature {
            body["temperature"] = json!(t);
        }
        // Reasoning models: map thinking level to reasoning_effort.
        if !matches!(params.model.thinking_level.as_str(), "none" | "") {
            body["reasoning_effort"] = json!(params.model.thinking_level);
        }

        ProviderRequest {
            url: format!("{base}/chat/completions"),
            headers: vec![
                ("authorization".into(), format!("Bearer {key}")),
                ("content-type".into(), "application/json".into()),
            ],
            body,
            sse_style: SseStyle::OpenAi,
        }
    }

    fn anthropic_request(&self, params: &CompletionParams, key: &str) -> ProviderRequest {
        let msgs: Vec<Value> = params
            .messages
            .iter()
            .map(|m| json!({"role": m.role, "content": m.text}))
            .collect();

        let mut body = json!({
            "model": params.model.model_id,
            "messages": msgs,
            "max_tokens": params.max_tokens.unwrap_or(MAX_TOKENS_DEFAULT),
            "stream": true,
        });
        if let Some(system) = &params.system {
            body["system"] = json!(system);
        }
        if !matches!(params.model.thinking_level.as_str(), "none" | "") {
            let budget = thinking_budget(&params.model.thinking_level);
            body["thinking"] = json!({"type": "enabled", "budget_tokens": budget});
        }

        ProviderRequest {
            url: "https://api.anthropic.com/v1/messages".into(),
            headers: vec![
                ("x-api-key".into(), key.into()),
                ("anthropic-version".into(), "2023-06-01".into()),
                ("content-type".into(), "application/json".into()),
            ],
            body,
            sse_style: SseStyle::Anthropic,
        }
    }

    fn google_request(&self, params: &CompletionParams, key: &str) -> ProviderRequest {
        let contents: Vec<Value> = params
            .messages
            .iter()
            .map(|m| {
                let role = if m.role == "assistant" { "model" } else { "user" };
                json!({"role": role, "parts": [{"text": m.text}]})
            })
            .collect();

        let mut body = json!({ "contents": contents });
        if let Some(system) = &params.system {
            body["systemInstruction"] = json!({"parts": [{"text": system}]});
        }
        let mut generation = json!({
            "maxOutputTokens": params.max_tokens.unwrap_or(MAX_TOKENS_DEFAULT),
        });
        if let Some(t) = params.temperature {
            generation["temperature"] = json!(t);
        }
        if !matches!(params.model.thinking_level.as_str(), "none" | "") {
            generation["thinkingConfig"] =
                json!({"thinkingBudget": thinking_budget(&params.model.thinking_level)});
        }
        body["generationConfig"] = generation;

        ProviderRequest {
            url: format!(
                "https://generativelanguage.googleapis.com/v1beta/models/{}:streamGenerateContent?alt=sse&key={}",
                params.model.model_id, key
            ),
            headers: vec![("content-type".into(), "application/json".into())],
            body,
            sse_style: SseStyle::Google,
        }
    }
}

/// Map thinking level to a token budget (Google/AAnthropic thinking budgets).
pub fn thinking_budget(level: &str) -> u32 {
    match level {
        "minimal" => 256,
        "low" => 1024,
        "medium" => 4096,
        "high" => 16384,
        _ => 0,
    }
}

/// Extract a text delta from one SSE JSON payload of the given style.
pub fn extract_delta(style: SseStyle, payload: &Value) -> Option<String> {
    match style {
        SseStyle::OpenAi => payload["choices"][0]["delta"]["content"]
            .as_str()
            .map(String::from),
        SseStyle::Anthropic => match payload["type"].as_str() {
            Some("content_block_delta") => payload["delta"]["text"].as_str().map(String::from),
            _ => None,
        },
        SseStyle::Google => payload["candidates"][0]["content"]["parts"][0]["text"]
            .as_str()
            .map(String::from),
    }
}

/// Extract token usage when the provider reports it.
pub fn extract_usage(style: SseStyle, payload: &Value) -> Option<(u64, u64)> {
    let usage = match style {
        SseStyle::Anthropic => payload.get("usage")?,
        _ => payload.get("usage")?,
    };
    let input = usage["input_tokens"]
        .as_u64()
        .or_else(|| usage["prompt_tokens"].as_u64())?;
    let output = usage["output_tokens"]
        .as_u64()
        .or_else(|| usage["completion_tokens"].as_u64())?;
    Some((input, output))
}

/// True when this SSE payload marks the end of the stream.
pub fn is_stream_done(style: SseStyle, payload: &Value) -> bool {
    match style {
        SseStyle::OpenAi => payload["choices"][0]["finish_reason"].is_string(),
        SseStyle::Anthropic => payload["type"].as_str() == Some("message_stop"),
        SseStyle::Google => payload["candidates"][0]["finishReason"].is_string(),
    }
}
