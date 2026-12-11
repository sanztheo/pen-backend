//! Model pricing / token accounting helpers (port of `services/ai/pricing*`).

/// Rough USD cost per 1M tokens for the supported providers' default models.
/// Used for admin AI-cost dashboards (`/api/admin/metrics/ai-costs`).
pub fn estimate_cost_usd(model: &str, prompt_tokens: u64, completion_tokens: u64) -> f64 {
    let (in_per_m, out_per_m) = match model {
        m if m.starts_with("gpt-4o") => (2.50, 10.00),
        m if m.starts_with("gpt-4.1") => (2.00, 8.00),
        m if m.starts_with("gpt-4o-mini") => (0.15, 0.60),
        m if m.starts_with("o3") || m.starts_with("o4") => (10.00, 40.00),
        m if m.starts_with("claude-3-7") || m.starts_with("claude-sonnet-4") => (3.00, 15.00),
        m if m.starts_with("claude-opus-4") => (15.00, 75.00),
        m if m.starts_with("claude-haiku") => (0.80, 4.00),
        m if m.starts_with("gemini-2.5-pro") => (1.25, 10.00),
        m if m.starts_with("gemini-2.5-flash-lite") => (0.10, 0.40),
        m if m.starts_with("gemini-2.5-flash") || m.starts_with("gemini-3") => (0.30, 2.50),
        m if m.starts_with("deepseek") => (0.27, 1.10),
        m if m.starts_with("kimi") || m.starts_with("moonshot") => (0.60, 2.50),
        m if m.starts_with("grok") => (3.00, 15.00),
        _ => (1.00, 3.00),
    };
    (prompt_tokens as f64 * in_per_m + completion_tokens as f64 * out_per_m) / 1_000_000.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cost_math() {
        let c = estimate_cost_usd("gpt-4o", 1_000_000, 1_000_000);
        assert!((c - 12.50).abs() < 1e-9);
    }
}
