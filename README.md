# pen-backend

> Pennote API — **Rust + axum + sqlx**. Multi-provider AI streaming, Yjs collaboration, Paddle billing, RAG with pgvector.

[![License: AGPL v3](https://img.shields.io/badge/License-AGPL%20v3-blue.svg)](https://www.gnu.org/licenses/agpl-3.0)
[![Rust](https://img.shields.io/badge/Rust-1.83-CE422B?logo=rust&logoColor=white)]()
[![axum](https://img.shields.io/badge/axum-0.8-000000)]()

> **Translations:** [Français](README.fr.md) · [Español](README.es.md) · [Deutsch](README.de.md) · [Italiano](README.it.md) · [Português](README.pt.md) · [中文](README.zh.md) · [日本語](README.ja.md) · [العربية](README.ar.md)

> **🟡 Project status — open source from May 2026.** Pennote was built as a SaaS but never reached product-market fit (we shipped to ~50 users, no traction). Rather than letting the code rot privately, we open-sourced it. Use it, fork it, learn from it, host your own. Issues and PRs are welcome — see [`CONTRIBUTING.md`](CONTRIBUTING.md). Maintenance is best-effort.

> **🦀 Rewritten in Rust (December 2026).** This repository used to be a Node.js/Express/Prisma service (TypeScript is still available at commit `84dbbe22` on `main`). The rewrite keeps the same HTTP/WebSocket API surface and the same Postgres schema, but the implementation is now a Cargo workspace. Migration status per module: [`docs/PORTING_STATUS.md`](docs/PORTING_STATUS.md).

## What it is

The HTTP / WebSocket API behind Pennote. A Rust (axum) service with sqlx against two Postgres schemas (main + pgvector for embeddings), AI streaming over SSE with multi-provider failover, and Yjs WebSocket collaboration with Postgres persistence.

## Highlights

- **Dual Postgres schemas** — main app data plus a separate pgvector schema for RAG embeddings (`migrations/` + `deploy/embeddings-schema.sql`, both generated from the former Prisma schemas)
- **Multi-provider AI failover** — Anthropic, OpenAI, Google, DeepSeek, Moonshot, xAI over streaming SSE; provider routing per model with timeout + fallback chain
- **AI SDK-compatible streaming** — the chat endpoints emit Vercel AI SDK UI-message-stream frames (`start`, `text-delta`, `finish`, `data: [DONE]`), so existing frontends keep working
- **Yjs CRDT collaboration** — WebSocket endpoint (`/ws/collaboration/:pageId`) speaking the y-protocols wire format on top of `yrs`, with Postgres-backed snapshots
- **Quiz pipeline** — AI generation with strict plan quotas, mechanical grading, preset sequences (BAC/BREVET/PARTIELS)
- **Background jobs** — Redis queue (BullMQ replacement) with delayed jobs, retries and monthly quota resets; in-process loop plus a dedicated `pen-worker` binary
- **Single-replica boot guard** — the server refuses to boot if `REPLICA_COUNT > 1`; the Yjs document map and caches are in-memory
- **Paddle webhook idempotency** — raw-body HMAC signature verification (constant-time) with double-processing guards on subscription lifecycle events
- **Strict configuration** — required env vars fail fast at boot (no silent defaults)

## Tech stack

| Layer | Choice |
|-------|--------|
| Language | Rust 2021 (1.83+) |
| HTTP | axum 0.8, tower-http (CORS, compression, limits) |
| Database | PostgreSQL via sqlx 0.8 (dual pool) |
| Vector DB | pgvector (separate Postgres schema) |
| Cache / queues | Redis (`redis` crate — cache, rate limiting, job queues) |
| Auth | Clerk session JWTs verified against the instance JWKS |
| Billing | Paddle (HMAC webhook verification + REST checkout/portal) |
| AI | reqwest SSE streaming — 6 providers, 3 wire formats (OpenAI-compatible, Anthropic Messages, Google generateContent) |
| Realtime | `axum::ws` + `yrs` (Yjs CRDT) |
| Email | Resend (HTTP API) |
| Validation | serde + explicit handlers |

## Quick start

```bash
# Clone
git clone https://github.com/sanztheo/pen-backend.git
cd pen-backend

# Configure
cp .env.example .env
# Fill in DATABASE_URL, EMBEDDING_DATABASE_URL, REDIS_URL, CLERK_SECRET_KEY, PADDLE_*…

# Apply schemas
psql "$DATABASE_URL" -f migrations/0001_init.sql
psql "$DATABASE_URL" -f migrations/0002_extra_indexes.sql
psql "$EMBEDDING_DATABASE_URL" -f deploy/embeddings-schema.sql

# Run (port 3001)
cargo run -p pen-server     # HTTP + WebSocket server
cargo run -p pen-worker     # optional dedicated job worker
```

Migrations are embedded in the binary and applied automatically at boot in
development (`Db::migrate`); production should apply them explicitly (see
`CLAUDE.md`).

## Environment variables

The repo ships an `.env.example` with the full list. Critical variables:

| Variable | Purpose |
|----------|---------|
| `DATABASE_URL` | Main Postgres schema |
| `EMBEDDING_DATABASE_URL` | pgvector schema (RAG) |
| `REDIS_URL` | Cache, rate limiting, job queues |
| `CLERK_SECRET_KEY` | Auth (session token verification) |
| `PADDLE_*` / `PRODUCT` / `PREMIUMMONTHLY`… | Billing (all mandatory at boot) |
| `OPENAI_API_KEY`, `ANTHROPIC_API_KEY`, `GEMINI_API_KEY`, `DEEPSEEK_API_KEY`, `XAI_API_KEY`, `MOONSHOT_API_KEY` | AI providers (optional — missing key disables the provider) |
| `CLIENT_URL` | CORS allow-list (comma-separated) |
| `REPLICA_COUNT` | Must stay `1` (boot guard) |

## API

~200 endpoints under `/api/*` (auth, workspaces, projects, pages, content,
AI chat, assistant, conversations, quiz, billing, limits, credits, agents,
admin, beta, updates, jobs) plus `/health` and the WebSocket endpoints
(`/ws/collaboration/:pageId`, `/ws/save/:pageId`, `/ws/quiz-progress/:processId`).
The full mapping from the former Express routes lives in
[`docs/PORTING_STATUS.md`](docs/PORTING_STATUS.md).

## Development

```bash
cargo check --workspace          # fast type-check
cargo test --workspace           # unit tests
cargo clippy --workspace         # lints
cargo build --release            # production binaries
```

CI (`.github/workflows/ci.yml`) runs check + clippy + tests + build on every
push.

## License

AGPL v3 — see [LICENSE](LICENSE).
