//! Server-Sent Events helpers (port of `src/utils/sse.ts`).

use serde_json::Value;

/// Standard SSE response headers (text/event-stream, no buffering).
pub fn sse_headers() -> [(axum::http::HeaderName, &'static str); 4] {
    use axum::http::HeaderName;
    [
        (HeaderName::from_static("content-type"), "text/event-stream"),
        (HeaderName::from_static("cache-control"), "no-cache"),
        (HeaderName::from_static("connection"), "keep-alive"),
        (HeaderName::from_static("x-accel-buffering"), "no"),
    ]
}

/// Format one SSE `data:` frame.
pub fn sse_data(payload: &Value) -> String {
    format!("data: {}\n\n", payload)
}

/// Format one SSE event frame with an explicit event name.
pub fn sse_event(event: &str, payload: &Value) -> String {
    format!("event: {event}\ndata: {payload}\n\n")
}

/// SSE comment (keep-alive ping).
pub fn sse_comment() -> &'static str {
    ": ping\n\n"
}
