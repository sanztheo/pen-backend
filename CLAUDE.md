# CLAUDE.md

This file provides guidance to AI coding agents when working with code in this repository.

> **Project status (open source from May 2026):** Pennote was built as a SaaS but never reached product-market fit (we shipped to ~50 users, no traction). Rather than letting the code rot privately, we open-sourced it. Use it, fork it, learn from it, host your own. Issues and PRs are welcome — see [`CONTRIBUTING.md`](CONTRIBUTING.md). Maintenance is best-effort.

> **🦀 Rust rewrite (December 2026).** The service is a Cargo workspace (axum + sqlx + Redis). The former Node.js/TypeScript implementation is preserved at commit `84dbbe22` on `main`; migration status per module is in [`docs/PORTING_STATUS.md`](docs/PORTING_STATUS.md).

## Commands

```bash
cargo run -p pen-server       # API + WebSocket server (default port 3001)
cargo run -p pen-worker       # dedicated background worker (jobs, crons)
cargo check --workspace       # fast type-check
cargo test --workspace        # unit tests
cargo clippy --workspace      # lints (CI-enforced, warnings denied in CI)
cargo build --release         # production build
```

Schemas:

```bash
psql "$DATABASE_URL" -f migrations/0001_init.sql
psql "$DATABASE_URL" -f migrations/0002_extra_indexes.sql
psql "$EMBEDDING_DATABASE_URL" -f deploy/embeddings-schema.sql   # pgvector
```

Migrations are also embedded in the binaries (`sqlx::migrate!`) and applied
automatically at boot outside production.

## Tech stack

- Rust 2021 (1.83+), axum 0.8, tower-http (CORS, compression, request limits)
- PostgreSQL via sqlx 0.8 — **dual pools**: main schema + embeddings schema (pgvector)
- Redis (`redis` crate) — cache, sliding-window rate limiting, job queues (BullMQ replacement)
- `yrs` 0.17 — Yjs CRDT collaboration over WebSocket (y-protocols wire format in `pen-server/src/ws.rs`)
- Auth: Clerk session JWTs verified against the instance JWKS (cached 1 h)
- Billing: Paddle (HMAC webhook verification + REST checkout/portal)
- AI: reqwest SSE streaming — Anthropic Messages, OpenAI-compatible, Google generateContent; AI SDK UI-message-stream frames

## Project context

- **TypeScript reference implementation** — commit `84dbbe22` on `main`. Use it as the behavioral source of truth when a behavior is unclear; the Rust code keeps the same HTTP/WebSocket API and Postgres schema.
- **Strict environment configuration** — required env vars are validated at boot (`pen_core::config::Config::from_env`); the process must **fail fast** when something is missing. Never add silent defaults for mandatory config. Optional providers may default to `None` and disable themselves.
- **Production safety rule** — `REPLICA_COUNT > 1` refuses to boot: the Yjs document map and several caches are in-memory and single-replica only.
- **Billing is all-or-nothing** — every Paddle-related env var is mandatory at boot.

## Project rules (apply to all contributions)

These rules apply to the Rust code too:

1. **Fail fast on configuration** — never mask a missing env var with a default value (see Strict environment configuration).
2. **Avoid `unsafe` and unbounded `unwrap()` in server paths** — propagate errors (`anyhow`/`ApiError`), reserve `unwrap()` for truly infallible cases with a comment.
3. **Typed handlers, no stringly-typed JSON** — request/response bodies use serde structs; no `serde_json::Value` where a typed model exists.
4. **AI prompts must use XML format** — with an English schema.
5. **Every log line uses a domain prefix** — `[BOOT]`, `[AUTH]`, `[AI]`, `[WS]`, `[JOBS]`, `[BILLING]`, etc. Use `tracing` with structured fields.
6. **Keep files focused** — aim for files under ~300 lines; split modules when they grow.
7. **Database access lives in `pen-core::db`** — route handlers call repository functions, they don't inline complex SQL.
8. **API parity** — unless asked otherwise, keep the former Express paths, response shapes and error codes.

## Deployment

- Docker image build: `Dockerfile` (multi-stage, `rust:1.83` builder).
- Railway: `railway.json` (Dockerfile builder, healthcheck `/health`, 1 replica).
- Environment variables: see `README.md` and `.env.example`.

## Git and GitHub workflow

- Before writing code, check `git status` to confirm the working tree is clean.
- Once you have finished making changes, commit them and push to the remote repository.
- After committing and pushing, open a pull request with `gh` unless the user asked you not to.
- After opening a pull request, add a comment to the pull request with `gh` summarizing the changes that were made.
