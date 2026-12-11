//! Paddle billing — webhook signature verification and event mapping.
//!
//! Port of `src/routes/paddleWebhookHelpers.ts` + signature scheme of
//! `paddle.webhooks.unmarshal` (HMAC-SHA256 over `ts:raw_body`).

use anyhow::{anyhow, bail, Result};
use base64::Engine;
use hmac::{Hmac, Mac};
use serde_json::Value;
use sha2::Sha256;

use crate::config::{PaddleConfig, SubscriptionPlan};

/// Replay-protection window for the `ts=` field of `Paddle-Signature`.
pub const SIGNATURE_TOLERANCE_SECONDS: i64 = 300;

type HmacSha256 = Hmac<Sha256>;

/// Verify `Paddle-Signature: ts=…;h1=…` against the raw body.
pub fn verify_paddle_signature(
    webhook_secret: &str,
    signature_header: &str,
    raw_body: &[u8],
    now_unix: i64,
    tolerance_seconds: i64,
) -> Result<()> {
    let mut ts: Option<String> = None;
    let mut h1: Option<String> = None;
    for part in signature_header.split(';') {
        let part = part.trim();
        if let Some(v) = part.strip_prefix("ts=") {
            ts = Some(v.to_string());
        } else if let Some(v) = part.strip_prefix("h1=") {
            h1 = Some(v.to_string());
        }
    }
    let ts = ts.ok_or_else(|| anyhow!("Paddle-Signature missing ts"))?;
    let h1 = h1.ok_or_else(|| anyhow!("Paddle-Signature missing h1"))?;

    let ts_unix: i64 = ts.parse().map_err(|_| anyhow!("invalid ts in signature"))?;
    if (now_unix - ts_unix).abs() > tolerance_seconds {
        bail!("Paddle signature timestamp outside tolerance");
    }

    let key = base64::engine::general_purpose::STANDARD
        .decode(webhook_secret.trim())
        .map_err(|e| anyhow!("PADDLE_WEBHOOK_SECRET is not valid base64: {e}"))?;

    let mut mac = HmacSha256::new_from_slice(&key)?;
    mac.update(ts.as_bytes());
    mac.update(b":");
    mac.update(raw_body);
    let expected = hex::encode(mac.finalize().into_bytes());

    if !constant_time_eq(expected.as_bytes(), h1.to_ascii_lowercase().as_bytes()) {
        bail!("Paddle signature mismatch");
    }
    Ok(())
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

/// Custom data passed through Paddle checkout for user identification.
pub fn extract_clerk_user_id(data: &Value) -> Option<String> {
    let custom = data.get("customData").or_else(|| data.get("custom_data"))?;
    custom
        .get("clerkUserId")
        .or_else(|| custom.get("clerk_user_id"))
        .and_then(|v| v.as_str())
        .map(String::from)
}

pub fn extract_string(data: &Value, key: &str, fallback_key: &str) -> Option<String> {
    data.get(key)
        .or_else(|| data.get(fallback_key))
        .and_then(|v| v.as_str())
        .map(String::from)
}

/// The first item's price/product of a subscription payload (activation events).
pub fn extract_first_item(data: &Value) -> Option<(String, String)> {
    let items = data.get("items")?.as_array()?;
    let first = items.first()?;
    let price_id = first
        .get("priceId")
        .or_else(|| first.get("price_id"))?
        .as_str()?
        .to_string();
    let product_id = first
        .get("productId")
        .or_else(|| first.get("product_id"))
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    Some((price_id, product_id))
}

/// Map a Paddle event to a subscription plan, when the event carries one.
pub fn plan_from_event(config: &PaddleConfig, data: &Value) -> Option<SubscriptionPlan> {
    if let Some((price_id, product_id)) = extract_first_item(data) {
        if config.is_premium_price(&price_id) || config.is_premium_product(&product_id) {
            return Some(SubscriptionPlan::Premium);
        }
        if config.is_ultra_price(&price_id) || config.is_ultra_product(&product_id) {
            return Some(SubscriptionPlan::Ultra);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use base64::Engine;

    #[test]
    fn paddle_signature_roundtrip() {
        let secret = base64::engine::general_purpose::STANDARD.encode(b"super-secret-key");
        let body = br#"{"event_id":"evt_1","event_type":"subscription.activated"}"#;
        let ts = "1700000000";
        let key = base64::engine::general_purpose::STANDARD
            .decode(secret.trim())
            .unwrap();
        let mut mac = HmacSha256::new_from_slice(&key).unwrap();
        mac.update(ts.as_bytes());
        mac.update(b":");
        mac.update(body);
        let h1 = hex::encode(mac.finalize().into_bytes());
        let header = format!("ts={ts};h1={h1}");

        assert!(verify_paddle_signature(&secret, &header, body, 1700000000, 300).is_ok());
        // Tampered body must fail.
        assert!(verify_paddle_signature(&secret, &header, br#"{"x":1}"#, 1700000000, 300).is_err());
        // Expired ts must fail.
        assert!(verify_paddle_signature(&secret, &header, body, 1700001000, 300).is_err());
    }

    #[test]
    fn extracts_custom_data() {
        let v: Value = serde_json::from_str(
            r#"{"customData":{"clerkUserId":"user_123"}}"#,
        )
        .unwrap();
        assert_eq!(extract_clerk_user_id(&v).as_deref(), Some("user_123"));
    }
}
