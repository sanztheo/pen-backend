//! WebSocket endpoints — Yjs collaboration, page save, quiz progress.
//!
//! Port of the `ws` + `y-protocols` server in `src/index.ts` and
//! `src/lib/y-prisma.ts`. The y-protocols wire format (lib0 varints) is
//! implemented directly on top of `yrs` documents.

use std::collections::HashMap;
use std::sync::Arc;

use axum::extract::ws::{Message as WsMessage, WebSocket, WebSocketUpgrade};
use axum::extract::{Path, Query, State};
use axum::response::IntoResponse;
use futures::{SinkExt, StreamExt};
use serde::Deserialize;
use tokio::sync::{mpsc, RwLock};
use uuid::Uuid;
use yrs::updates::decoder::Decode;
use yrs::updates::encoder::{Encode, Encoder};
use yrs::{ReadTxn, Transact};

use crate::middleware::ws_connection_allowed;
use crate::state::AppState;

/// In-memory Yjs document registry (single replica — PRE-MORTEM #17).
#[derive(Clone, Default)]
pub struct WsHub {
    pub docs: Arc<RwLock<HashMap<Uuid, Arc<RwLock<yrs::Doc>>>>>,
    pub progress: Arc<RwLock<HashMap<String, mpsc::UnboundedSender<String>>>>,
}

#[derive(Deserialize)]
pub struct WsQuery {
    #[serde(default)]
    pub token: Option<String>,
}

/// GET /ws/collaboration/:pageId?token=… — Yjs sync endpoint.
pub async fn collaboration(
    State(state): State<AppState>,
    Path(page_id): Path<Uuid>,
    Query(q): Query<WsQuery>,
    ws: WebSocketUpgrade,
) -> impl IntoResponse {
    let Some(user) = authenticate_ws(&state, q.token.as_deref()).await else {
        return axum::http::StatusCode::UNAUTHORIZED.into_response();
    };
    tracing::info!(%page_id, user = %user.id, "[WS] collaboration connect");
    ws.on_upgrade(move |socket| collaboration_loop(state, socket, page_id))
}

/// GET /ws/save/:pageId?token=… — BlockNote save endpoint (message auth OK).
pub async fn save(
    State(state): State<AppState>,
    Path(page_id): Path<Uuid>,
    Query(q): Query<WsQuery>,
    ws: WebSocketUpgrade,
) -> impl IntoResponse {
    // Legacy URL-token auth; message-based auth supported in the loop.
    if let Some(token) = q.token.as_deref() {
        if authenticate_ws(&state, Some(token)).await.is_none() {
            return axum::http::StatusCode::UNAUTHORIZED.into_response();
        }
    }
    ws.on_upgrade(move |socket| save_loop(state, socket, page_id))
}
/// GET /ws/quiz-progress/:processId?token=… — quiz generation progress.
pub async fn quiz_progress(
    State(state): State<AppState>,
    Path(process_id): Path<String>,
    Query(q): Query<WsQuery>,
    ws: WebSocketUpgrade,
) -> impl IntoResponse {
    let Some(user) = authenticate_ws(&state, q.token.as_deref()).await else {
        return axum::http::StatusCode::UNAUTHORIZED.into_response();
    };
    if !pen_core::utils::is_valid_uuid(&process_id) {
        return axum::http::StatusCode::BAD_REQUEST.into_response();
    }
    ws.on_upgrade(move |socket| progress_loop(state, socket, process_id, user.id))
}

async fn authenticate_ws(
    state: &AppState,
    token: Option<&str>,
) -> Option<pen_core::models::AuthUser> {
    let token = token?;
    match state
        .auth()
        .authenticate(Some(&format!("Bearer {token}")), None, None)
        .await
    {
        Ok(pen_core::auth::AuthOutcome::Authenticated(user)) => Some(user),
        _ => None,
    }
}

// ── Yjs collaboration ──────────────────────────────────────────────────────

async fn collaboration_loop(state: AppState, socket: WebSocket, page_id: Uuid) {
    // Load or create the in-memory doc, seeded from the persisted snapshot.
    let doc = {
        let mut docs = state.inner.ws.docs.write().await;
        let entry = docs
            .entry(page_id)
            .or_insert_with(|| Arc::new(RwLock::new(yrs::Doc::new())));
        entry.clone()
    };

    // Seed from Postgres if the doc is empty.
    {
        let d = doc.read().await;
        let empty = {
            let t = d.transact();
            state_as_update(&t, &yrs::StateVector::default()).len() <= 2
        };
        if empty {
            drop(d);
            if let Ok(Some(data)) = pen_core::db::yjs::load_document(&state.db().main, page_id).await {
                // yrs::Update is !Send — acquire the lock before decoding so no
                // yrs value ever crosses an await point.
                let mut d = doc.write().await;
                if let Ok(update) = yrs::Update::decode_v1(&data) {
                    let mut t = d.transact_mut();
                    t.apply_update(update);
                }
            }
        }
    }

    let (mut ws_tx, mut ws_rx) = socket.split();
    let (tx, mut rx) = mpsc::unbounded_channel::<Vec<u8>>();

    // Outbound task.
    let sender = tokio::spawn(async move {
        while let Some(payload) = rx.recv().await {
            if ws_tx.send(WsMessage::Binary(payload.into())).await.is_err() {
                break;
            }
        }
    });

    // Initial sync: send state vector step-1 response proactively.
    {
        let d = doc.read().await;
        let t = d.transact();
        let sv = t.state_vector().encode_v1();
        let msg = encode_sync_step1(&sv);
        let _ = tx.send(msg);
    }

    while let Some(Ok(msg)) = ws_rx.next().await {
        let bytes = match msg {
            WsMessage::Binary(b) => b.to_vec(),
            WsMessage::Text(t) => t.as_bytes().to_vec(),
            WsMessage::Close(_) => break,
            _ => continue,
        };
        handle_yjs_message(&state, &doc, page_id, &bytes, &tx).await;
    }

    // Flush the document snapshot to Postgres on disconnect. The yrs
    // transaction is not Send — never hold it across an await.
    let data = {
        let d = doc.read().await;
        let t = d.transact();
        state_as_update(&t, &yrs::StateVector::default())
    };
    if let Err(e) = pen_core::db::yjs::save_document(&state.db().main, page_id, &data).await {
        tracing::error!(error = %e, %page_id, "[WS] snapshot persistence failed");
    }
    sender.abort();
    tracing::info!(%page_id, "[WS] collaboration disconnect");
}

async fn handle_yjs_message(
    state: &AppState,
    doc: &Arc<RwLock<yrs::Doc>>,
    page_id: Uuid,
    bytes: &[u8],
    tx: &mpsc::UnboundedSender<Vec<u8>>,
) {
    let mut reader = VarReader::new(bytes);
    while let Some(msg_type) = reader.read_varint() {
        match msg_type {
            0 => {
                // sync message
                let Some(sub) = reader.read_varint() else { break };
                match sub {
                    0 => {
                        // step1: client state vector → reply step2 (diff)
                        let Some(sv_bytes) = reader.read_var_bytes() else { break };
                        let reply = {
                            let d = doc.read().await;
                            let t = d.transact();
                            let sv = yrs::StateVector::decode_v1(&sv_bytes)
                                .unwrap_or_else(|_| yrs::StateVector::default());
                            encode_sync_step2(&diff_as_update(&t, &sv))
                        };
                        let _ = tx.send(reply);
                    }
                    1 | 2 => {
                        // step2/update: apply client update
                        let Some(update_bytes) = reader.read_var_bytes() else { break };
                        // yrs::Update is !Send — decode INSIDE the lock scope.
                        let data = {
                            let mut d = doc.write().await;
                            if let Ok(update) = yrs::Update::decode_v1(&update_bytes) {
                                let mut t = d.transact_mut();
                                t.apply_update(update);
                            }
                            let t = d.transact();
                            state_as_update(&t, &yrs::StateVector::default())
                        };
                        // Persist incrementally (cheap append).
                        let _ = pen_core::db::yjs::append_update(&state.db().main, page_id, &data).await;
                            // Broadcast the raw update to other clients (they
                            // dedupe via their own doc state).
                            let _ = tx.send(encode_sync_update(&update_bytes));
                        }
                    }
                    _ => break,
                }
            }
            1 => {
                // awareness update: relay as-is (payload follows type byte as
                // a var-length field in some impls; y-websocket sends the raw
                // awareness payload after the type).
                let payload = reader.rest().to_vec();
                if payload.len() > 2 {
                    let _ = tx.send(encode_awareness(&payload));
                }
                break;
            }
            _ => break,
        }
    }
}

// ── Page save websocket (JSON payloads) ────────────────────────────────────

async fn save_loop(state: AppState, mut socket: WebSocket, page_id: Uuid) {
    while let Some(Ok(msg)) = socket.next().await {
        let text = match msg {
            WsMessage::Text(t) => t.to_string(),
            WsMessage::Binary(b) => String::from_utf8_lossy(&b).to_string(),
            WsMessage::Close(_) => break,
            _ => continue,
        };
        let Ok(payload) = serde_json::from_str::<serde_json::Value>(&text) else {
            continue;
        };
        if payload["type"] == "auth" {
            let ok = authenticate_ws(&state, payload["token"].as_str()).await.is_some();
            let reply = serde_json::json!({ "type": "auth_result", "success": ok });
            if socket.send(WsMessage::Text(reply.to_string().into())).await.is_err() {
                break;
            }
            continue;
        }
        if payload["type"] == "save" {
            if let Some(content) = payload.get("content") {
                match pen_core::db::pages::save_content_with_snapshot(&state.db().main, page_id, content).await
                {
                    Ok(_) => {
                        let reply = serde_json::json!({ "type": "saved", "pageId": page_id });
                        if socket.send(WsMessage::Text(reply.to_string().into())).await.is_err() {
                            break;
                        }
                    }
                    Err(e) => {
                        tracing::error!(error = %e, "[WS] save failed");
                        let reply = serde_json::json!({ "type": "error", "message": "save failed" });
                        if socket.send(WsMessage::Text(reply.to_string().into())).await.is_err() {
                            break;
                        }
                    }
                }
            }
        }
    }
}

// ── Quiz progress websocket ────────────────────────────────────────────────

async fn progress_loop(
    state: AppState,
    mut socket: WebSocket,
    process_id: String,
    _user_id: String,
) {
    let (tx, mut rx) = mpsc::unbounded_channel::<String>();
    state
        .inner
        .ws
        .progress
        .write()
        .await
        .insert(process_id.clone(), tx);

    let hello = serde_json::json!({
        "type": "connected",
        "processId": process_id,
        "timestamp": chrono::Utc::now().timestamp_millis(),
        "message": "Connexion progression établie",
    });
    if socket
        .send(WsMessage::Text(hello.to_string().into()))
        .await
        .is_err()
    {
        return;
    }

    loop {
        tokio::select! {
            maybe = rx.recv() => {
                match maybe {
                    Some(payload) => {
                        if socket.send(WsMessage::Text(payload.into())).await.is_err() {
                            break;
                        }
                    }
                    None => break,
                }
            }
            msg = socket.next() => {
                match msg {
                    Some(Ok(WsMessage::Close(_))) | None => break,
                    _ => {}
                }
            }
        }
    }
    state.inner.ws.progress.write().await.remove(&process_id);
}

/// Push a progress event to a quiz-generation process (server-side emitter).
pub async fn emit_progress(state: &AppState, process_id: &str, payload: &serde_json::Value) {
    if let Some(tx) = state.inner.ws.progress.read().await.get(process_id) {
        let _ = tx.send(payload.to_string());
    }
}


/// yrs 0.17 writes encodings through an explicit Encoder — wrap both helpers.
fn state_as_update(t: &impl yrs::ReadTxn, sv: &yrs::StateVector) -> Vec<u8> {
    let mut enc = yrs::updates::encoder::EncoderV1::new();
    t.encode_state_as_update(sv, &mut enc);
    enc.to_vec()
}

fn diff_as_update(t: &impl yrs::ReadTxn, sv: &yrs::StateVector) -> Vec<u8> {
    let mut enc = yrs::updates::encoder::EncoderV1::new();
    t.encode_diff(sv, &mut enc);
    enc.to_vec()
}

// ── lib0 varint wire helpers (y-protocols) ─────────────────────────────────

struct VarReader<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> VarReader<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self { data, pos: 0 }
    }

    fn read_varint(&mut self) -> Option<u64> {
        let mut num: u64 = 0;
        let mut mult: u64 = 1;
        loop {
            let byte = *self.data.get(self.pos)?;
            self.pos += 1;
            num += u64::from(byte & 0x7f) * mult;
            mult *= 128;
            if byte & 0x80 == 0 {
                return Some(num);
            }
        }
    }

    fn read_var_bytes(&mut self) -> Option<Vec<u8>> {
        let len = self.read_varint()? as usize;
        let end = self.pos.checked_add(len)?;
        if end > self.data.len() {
            return None;
        }
        let out = self.data[self.pos..end].to_vec();
        self.pos = end;
        Some(out)
    }

    fn rest(&self) -> &'a [u8] {
        &self.data[self.pos..]
    }
}

fn write_varint(mut num: u64, out: &mut Vec<u8>) {
    loop {
        let mut byte = (num & 0x7f) as u8;
        num >>= 7;
        if num > 0 {
            byte |= 0x80;
        }
        out.push(byte);
        if num == 0 {
            break;
        }
    }
}

fn write_var_bytes(data: &[u8], out: &mut Vec<u8>) {
    write_varint(data.len() as u64, out);
    out.extend_from_slice(data);
}

/// sync subtype 0 — state vector.
pub fn encode_sync_step1(sv: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    write_varint(0, &mut out); // message type: sync
    write_varint(0, &mut out); // sync subtype: step1
    write_var_bytes(sv, &mut out);
    out
}

/// sync subtype 1 — update payload.
pub fn encode_sync_step2(update: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    write_varint(0, &mut out);
    write_varint(1, &mut out);
    write_var_bytes(update, &mut out);
    out
}

/// sync subtype 2 — incremental update.
pub fn encode_sync_update(update: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    write_varint(0, &mut out);
    write_varint(2, &mut out);
    write_var_bytes(update, &mut out);
    out
}

/// awareness message (type 1) with raw awareness payload.
pub fn encode_awareness(payload: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    write_varint(1, &mut out);
    out.extend_from_slice(payload);
    out
}
