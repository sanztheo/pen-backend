//! Shared utilities — port of `src/utils/*` and `src/lib/retry*.ts`.

pub mod sse;
pub mod tokens;

use std::time::Duration;

use anyhow::Result;

/// Retry with exponential backoff + jitter (port of `retryWithBackoff.ts`).
pub async fn retry_with_backoff<T, F, Fut>(
    label: &str,
    attempts: u32,
    base_delay: Duration,
    mut op: F,
) -> Result<T>
where
    F: FnMut() -> Fut,
    Fut: std::future::Future<Output = Result<T>>,
{
    let mut last_err = anyhow::anyhow!("retry: no attempt ran");
    for attempt in 0..attempts {
        match op().await {
            Ok(v) => return Ok(v),
            Err(e) => {
                last_err = e;
                let jitter = rand::random::<u64>() % 250;
                let delay = base_delay * 2u32.pow(attempt) + Duration::from_millis(jitter);
                tracing::warn!(
                    target: "retry",
                    %label,
                    attempt = attempt + 1,
                    delay_ms = delay.as_millis() as u64,
                    error = %last_err,
                    "operation failed, retrying"
                );
                tokio::time::sleep(delay).await;
            }
        }
    }
    Err(last_err.context(format!("retry exhausted for {label}")))
}

/// Wrap a future with a timeout (port of `utils/timeout.ts`).
pub async fn with_timeout<T>(label: &str, duration: Duration, fut: impl std::future::Future<Output = T>) -> Result<T> {
    match tokio::time::timeout(duration, fut).await {
        Ok(v) => Ok(v),
        Err(_) => Err(anyhow::anyhow!("timeout after {:?} during {label}", duration)),
    }
}

/// Clerk API timeout (parity with `CLERK_TIMEOUT_MS`).
pub const CLERK_TIMEOUT: Duration = Duration::from_secs(10);

/// Conservative token estimate (chars/4) used for budgeting.
/// TODO(port): replace with tiktoken-rs exact counts where the TS code used tiktoken.
pub fn estimate_tokens(text: &str) -> usize {
    text.chars().count() / 4 + 1
}

/// Strip control characters from user-supplied titles/names.
pub fn sanitize_text(input: &str, max_len: usize) -> String {
    let cleaned: String = input
        .chars()
        .filter(|c| !c.is_control() || *c == '\n' || *c == '\t')
        .collect();
    cleaned.trim().chars().take(max_len).collect()
}

/// Shared UUID validation (port of `middlewares/validateUUID.ts`).
pub fn is_valid_uuid(s: &str) -> bool {
    uuid::Uuid::parse_str(s).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitize_truncates() {
        assert_eq!(sanitize_text("  hello\x00world  ", 100), "helloworld");
        assert_eq!(sanitize_text("abcdef", 3), "abc");
    }

    #[test]
    fn uuid_check() {
        assert!(is_valid_uuid("7c9e6679-7425-40de-944b-e07fc1f90ae7"));
        assert!(!is_valid_uuid("not-a-uuid"));
    }

    #[tokio::test]
    async fn retry_succeeds_after_failures() {
        let mut n = 0;
        let result: Result<i32> = retry_with_backoff("test", 3, Duration::from_millis(1), || {
            n += 1;
            async move {
                if n < 3 {
                    Err(anyhow::anyhow!("boom"))
                } else {
                    Ok(42)
                }
            }
        })
        .await;
        assert_eq!(result.unwrap(), 42);
    }
}
