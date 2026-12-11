//! Selectable AI models (3-tier pricing). Port of `src/config/models/selectable.ts`.

use serde::{Deserialize, Serialize};

use crate::config::SubscriptionPlan;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CreditTier {
    Eco,
    Standard,
    Premium,
    Elite,
}

impl CreditTier {
    fn parse(raw: &str) -> Self {
        match raw {
            "standard" => Self::Standard,
            "premium" => Self::Premium,
            "elite" => Self::Elite,
            _ => Self::Eco,
        }
    }

    /// Credits consumed per action for this tier.
    pub fn multiplier(self) -> f64 {
        match self {
            Self::Eco => 1.0,
            Self::Standard => 2.0,
            Self::Premium => 3.0,
            Self::Elite => 5.0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Provider {
    Openai,
    Google,
    Anthropic,
    Deepseek,
    Moonshot,
    Xai,
}

impl Provider {
    pub fn parse(raw: &str) -> Self {
        match raw {
            "google" => Self::Google,
            "anthropic" => Self::Anthropic,
            "deepseek" => Self::Deepseek,
            "moonshot" => Self::Moonshot,
            "xai" => Self::Xai,
            _ => Self::Openai,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Openai => "openai",
            Self::Google => "google",
            Self::Anthropic => "anthropic",
            Self::Deepseek => "deepseek",
            Self::Moonshot => "moonshot",
            Self::Xai => "xai",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SelectableModel {
    /// Composite ID: "modelId:thinkingLevel".
    pub id: String,
    pub model_id: String,
    pub name: String,
    pub provider: Provider,
    pub icon: String,
    pub thinking_level: String,
    pub credit_tier: CreditTier,
    pub credit_multiplier: f64,
    pub required_plan: SubscriptionPlan,
}

/// (model_id, name, provider, icon, thinking_level, credit_tier, required_plan)
type Entry<'a> = (&'a str, &'a str, &'a str, &'a str, &'a str, &'a str, &'a str);

#[allow(clippy::type_complexity)]
static CATALOG: &[Entry] = &[
    // ── Tier: Eco (1 credit) ──────────────────────────────────────────────
    ("gemini-3-flash-preview", "Gemini 3 Flash Preview", "google", "google", "minimal", "eco", "free_user"),
    ("gemini-3-flash-preview", "Gemini 3 Flash Preview", "google", "google", "low", "eco", "free_user"),
    ("gemini-3-flash-preview", "Gemini 3 Flash Preview", "google", "google", "medium", "eco", "free_user"),
    ("gemini-3-flash-preview", "Gemini 3 Flash Preview", "google", "google", "high", "eco", "free_user"),
    ("gemini-2.5-flash", "Gemini 2.5 Flash", "google", "google", "none", "eco", "free_user"),
    ("gemini-2.5-flash", "Gemini 2.5 Flash", "google", "google", "low", "eco", "free_user"),
    ("gemini-2.5-flash", "Gemini 2.5 Flash", "google", "google", "medium", "eco", "free_user"),
    ("gemini-2.5-flash", "Gemini 2.5 Flash", "google", "google", "high", "eco", "free_user"),
    ("gemini-2.5-flash-lite", "Gemini 2.5 Flash Lite", "google", "google", "none", "eco", "free_user"),
    ("gemini-3.1-flash-lite-preview", "Gemini 3.1 Flash Lite", "google", "google", "minimal", "eco", "free_user"),
    ("gemini-3.1-flash-lite-preview", "Gemini 3.1 Flash Lite", "google", "google", "low", "eco", "free_user"),
    ("gemini-3.1-flash-lite-preview", "Gemini 3.1 Flash Lite", "google", "google", "medium", "eco", "free_user"),
    ("gemini-3.1-flash-lite-preview", "Gemini 3.1 Flash Lite", "google", "google", "high", "eco", "free_user"),
    ("gpt-4.1-nano", "GPT-4.1 Nano", "openai", "openai", "none", "eco", "free_user"),
    ("gpt-5-nano", "GPT-5 Nano", "openai", "openai", "low", "eco", "free_user"),
    ("gpt-5.4-nano", "GPT-5.4 Nano", "openai", "openai", "low", "eco", "free_user"),
    ("gpt-4.1-mini", "GPT-4.1 Mini", "openai", "openai", "none", "eco", "free_user"),
    ("gpt-4o-mini", "GPT-4o Mini", "openai", "openai", "none", "eco", "free_user"),
    ("gpt-5.1-codex-mini", "Codex Mini", "openai", "openai", "low", "eco", "premium"),
    ("gpt-5.1-codex-mini", "Codex Mini", "openai", "openai", "medium", "eco", "premium"),
    ("gpt-5.1-codex-mini", "Codex Mini", "openai", "openai", "high", "eco", "premium"),
    ("kimi-k2.5", "Kimi K2.5", "moonshot", "moonshot", "none", "eco", "premium"),
    ("kimi-k2.5", "Kimi K2.5", "moonshot", "moonshot", "low", "eco", "premium"),
    ("kimi-k2.5", "Kimi K2.5", "moonshot", "moonshot", "medium", "eco", "premium"),
    ("kimi-k2.5", "Kimi K2.5", "moonshot", "moonshot", "high", "eco", "premium"),
    ("kimi-k2-0905", "Kimi K2", "moonshot", "moonshot", "none", "eco", "free_user"),
    ("deepseek-chat", "DeepSeek Chat", "deepseek", "deepseek", "none", "eco", "premium"),
    ("deepseek-reasoner", "DeepSeek Reasoner", "deepseek", "deepseek", "none", "eco", "free_user"),
    ("gemma-4-31b-it", "Gemma 4 31B", "google", "google", "none", "eco", "premium"),
    ("gemma-4-26b-a4b-it", "Gemma 4 MoE", "google", "google", "none", "eco", "premium"),
    ("gemma-4-e4b-it", "Gemma 4 Mini", "google", "google", "none", "eco", "premium"),
    // ── Tier: Standard / Premium (Pro) ───────────────────────────────────
    ("gpt-5", "GPT-5", "openai", "openai", "low", "standard", "ultra"),
    ("gpt-5", "GPT-5", "openai", "openai", "medium", "standard", "ultra"),
    ("gpt-5", "GPT-5", "openai", "openai", "high", "premium", "ultra"),
    ("gpt-5-mini", "GPT-5 Mini", "openai", "openai", "low", "standard", "ultra"),
    ("gpt-5-mini", "GPT-5 Mini", "openai", "openai", "medium", "standard", "ultra"),
    ("gpt-5.1", "GPT-5.1", "openai", "openai", "low", "standard", "ultra"),
    ("gpt-5.1", "GPT-5.1", "openai", "openai", "medium", "standard", "ultra"),
    ("gpt-5.1", "GPT-5.1", "openai", "openai", "high", "premium", "ultra"),
    ("gemini-2.5-pro", "Gemini 2.5 Pro", "google", "google", "none", "standard", "ultra"),
    ("gemini-2.5-pro", "Gemini 2.5 Pro", "google", "google", "low", "standard", "ultra"),
    ("gemini-2.5-pro", "Gemini 2.5 Pro", "google", "google", "medium", "standard", "ultra"),
    ("gemini-2.5-pro", "Gemini 2.5 Pro", "google", "google", "high", "premium", "ultra"),
    ("gemini-3.1-pro-preview", "Gemini 3.1 Pro", "google", "google", "low", "standard", "ultra"),
    ("gemini-3.1-pro-preview", "Gemini 3.1 Pro", "google", "google", "medium", "standard", "ultra"),
    ("gemini-3.1-pro-preview", "Gemini 3.1 Pro", "google", "google", "high", "premium", "ultra"),
    ("gpt-4.1", "GPT-4.1", "openai", "openai", "none", "standard", "ultra"),
    ("o4-mini", "o4-mini", "openai", "openai", "low", "standard", "ultra"),
    ("o4-mini", "o4-mini", "openai", "openai", "medium", "standard", "ultra"),
    ("o4-mini", "o4-mini", "openai", "openai", "high", "premium", "ultra"),
    ("kimi-k2-thinking", "Kimi K2 Thinking", "moonshot", "moonshot", "high", "premium", "ultra"),
    ("kimi-k2.6", "Kimi K2.6", "moonshot", "moonshot", "none", "standard", "ultra"),
    ("kimi-k2.6", "Kimi K2.6", "moonshot", "moonshot", "low", "standard", "ultra"),
    ("kimi-k2.6", "Kimi K2.6", "moonshot", "moonshot", "medium", "standard", "ultra"),
    ("kimi-k2.6", "Kimi K2.6", "moonshot", "moonshot", "high", "premium", "ultra"),
    ("grok-3-mini", "Grok 3 Mini", "xai", "xai", "low", "standard", "ultra"),
    ("grok-3-mini", "Grok 3 Mini", "xai", "xai", "high", "premium", "ultra"),
    ("claude-haiku-4-5", "Claude Haiku 4.5", "anthropic", "anthropic", "none", "standard", "ultra"),
    ("claude-haiku-4-5", "Claude Haiku 4.5", "anthropic", "anthropic", "low", "standard", "ultra"),
    ("claude-haiku-4-5", "Claude Haiku 4.5", "anthropic", "anthropic", "medium", "standard", "ultra"),
    ("claude-haiku-4-5", "Claude Haiku 4.5", "anthropic", "anthropic", "high", "premium", "ultra"),
    // ── Tier: Premium / Elite (Ultra) ────────────────────────────────────
    ("claude-sonnet-4-5", "Claude Sonnet 4.5", "anthropic", "anthropic", "none", "premium", "ultra"),
    ("claude-sonnet-4-5", "Claude Sonnet 4.5", "anthropic", "anthropic", "low", "premium", "ultra"),
    ("claude-sonnet-4-5", "Claude Sonnet 4.5", "anthropic", "anthropic", "medium", "premium", "ultra"),
    ("claude-sonnet-4-5", "Claude Sonnet 4.5", "anthropic", "anthropic", "high", "elite", "ultra"),
    ("claude-sonnet-4-6", "Claude Sonnet 4.6", "anthropic", "anthropic", "none", "premium", "ultra"),
    ("claude-sonnet-4-6", "Claude Sonnet 4.6", "anthropic", "anthropic", "low", "premium", "ultra"),
    ("claude-sonnet-4-6", "Claude Sonnet 4.6", "anthropic", "anthropic", "medium", "premium", "ultra"),
    ("claude-sonnet-4-6", "Claude Sonnet 4.6", "anthropic", "anthropic", "high", "elite", "ultra"),
    ("gpt-5.2", "GPT-5.2", "openai", "openai", "low", "premium", "ultra"),
    ("gpt-5.2", "GPT-5.2", "openai", "openai", "medium", "premium", "ultra"),
    ("gpt-5.2", "GPT-5.2", "openai", "openai", "high", "elite", "ultra"),
    ("gpt-4o", "GPT-4o", "openai", "openai", "none", "premium", "ultra"),
    ("o3", "o3", "openai", "openai", "medium", "premium", "ultra"),
    ("o3", "o3", "openai", "openai", "high", "elite", "ultra"),
    ("grok-3", "Grok 3", "xai", "xai", "none", "premium", "ultra"),
    ("claude-opus-4-6", "Claude Opus 4.6", "anthropic", "anthropic", "none", "elite", "ultra"),
    ("claude-opus-4-6", "Claude Opus 4.6", "anthropic", "anthropic", "low", "elite", "ultra"),
    ("claude-opus-4-6", "Claude Opus 4.6", "anthropic", "anthropic", "medium", "elite", "ultra"),
    ("claude-opus-4-6", "Claude Opus 4.6", "anthropic", "anthropic", "high", "elite", "ultra"),
];

fn build(entry: &Entry<'_>) -> SelectableModel {
    let (model_id, name, provider, icon, thinking_level, tier, plan) = *entry;
    let tier = CreditTier::parse(tier);
    SelectableModel {
        id: format!("{model_id}:{thinking_level}"),
        model_id: model_id.to_string(),
        name: name.to_string(),
        provider: Provider::parse(provider),
        icon: icon.to_string(),
        thinking_level: thinking_level.to_string(),
        credit_tier: tier,
        credit_multiplier: tier.multiplier(),
        required_plan: SubscriptionPlan::parse(plan),
    }
}

/// Resolve a composite id ("modelId:thinkingLevel") to a selectable model.
pub fn find_selectable_model(composite_id: &str) -> Option<SelectableModel> {
    CATALOG
        .iter()
        .find(|e| format!("{}:{}", e.0, e.4) == composite_id)
        .map(build)
}

/// All selectable models (model-selector dropdown).
pub fn selectable_models() -> Vec<SelectableModel> {
    CATALOG.iter().map(build).collect()
}

/// Models allowed for a given plan (higher plans include lower ones).
pub fn models_for_plan(plan: SubscriptionPlan) -> Vec<SelectableModel> {
    CATALOG
        .iter()
        .map(build)
        .filter(|m| plan.rank() >= m.required_plan.rank())
        .collect()
}

/// Default eco model used when Free users get no model choice.
pub fn default_eco_model() -> SelectableModel {
    build(&CATALOG[0])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn composite_lookup_works() {
        let m = find_selectable_model("gpt-4o:none").expect("gpt-4o");
        assert_eq!(m.provider, Provider::Openai);
        assert_eq!(m.credit_tier, CreditTier::Premium);
        assert_eq!(m.required_plan, SubscriptionPlan::Ultra);
        assert!((m.credit_multiplier - 3.0).abs() < f64::EPSILON);
    }

    #[test]
    fn plan_filtering() {
        let free = models_for_plan(SubscriptionPlan::FreeUser);
        assert!(free.iter().all(|m| m.required_plan == SubscriptionPlan::FreeUser));
        let ultra = models_for_plan(SubscriptionPlan::Ultra);
        assert_eq!(ultra.len(), CATALOG.len());
    }

    #[test]
    fn unknown_model_rejected() {
        assert!(find_selectable_model("gpt-99:ultra").is_none());
    }
}
