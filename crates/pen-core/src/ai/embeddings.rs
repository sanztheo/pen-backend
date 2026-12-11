//! Embeddings for RAG — OpenAI endpoint with local-model hook.
//!
//! Port of `src/services/rag/embeddingService.ts`. The former local
//! `@xenova/transformers` path is replaced by the hosted endpoint; a native
//! model runner (ort/candle) can be slotted in behind `Embedder`.
//!
//! Vector storage lives in the embeddings schema (pgvector) — see
//! `db::Db::embeddings`.

use anyhow::Result;
use serde_json::json;

pub const EMBEDDING_MODEL: &str = "text-embedding-3-small";
pub const EMBEDDING_DIMS: usize = 1536;

pub struct Embedder {
    http: reqwest::Client,
    api_key: String,
}

impl Embedder {
    pub fn new(openai_api_key: String) -> Self {
        Self {
            http: reqwest::Client::new(),
            api_key: openai_api_key,
        }
    }

    /// Embed a batch of texts (max 2048 per request).
    pub async fn embed(&self, texts: &[String]) -> Result<Vec<Vec<f32>>> {
        let resp = self
            .http
            .post("https://api.openai.com/v1/embeddings")
            .bearer_auth(&self.api_key)
            .json(&json!({
                "model": EMBEDDING_MODEL,
                "input": texts,
            }))
            .send()
            .await?
            .error_for_status()?;
        let body: serde_json::Value = resp.json().await?;
        let mut out = Vec::with_capacity(texts.len());
        for item in body["data"].as_array().unwrap_or(&vec![]) {
            let vec: Vec<f32> = item["embedding"]
                .as_array()
                .map(|a| {
                    a.iter()
                        .filter_map(|v| v.as_f64())
                        .map(|f| f as f32)
                        .collect()
                })
                .unwrap_or_default();
            out.push(vec);
        }
        Ok(out)
    }
}

/// Cosine similarity over pgvector-compatible vectors (fallback scoring).
pub fn cosine_similarity(a: &[f32], b: &[f32]) -> f32 {
    if a.len() != b.len() || a.is_empty() {
        return 0.0;
    }
    let mut dot = 0.0;
    let mut na = 0.0;
    let mut nb = 0.0;
    for (x, y) in a.iter().zip(b) {
        dot += x * y;
        na += x * x;
        nb += y * y;
    }
    dot / (na.sqrt() * nb.sqrt() + 1e-9)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cosine() {
        let a = vec![1.0, 0.0];
        let b = vec![1.0, 0.0];
        assert!((cosine_similarity(&a, &b) - 1.0).abs() < 1e-6);
        let c = vec![0.0, 1.0];
        assert!(cosine_similarity(&a, &c).abs() < 1e-6);
    }
}
