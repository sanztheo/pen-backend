# Porting Status — Node.js/TypeScript → Rust

The TypeScript implementation (419 files, ~107k lines) is preserved at commit
`84dbbe22` on `main`. This document maps the old modules to their Rust
equivalents and lists what intentionally remains as follow-up work.

## Workspace layout

| Rust crate | Role | Replaces |
|-----------|------|----------|
| `crates/pen-core` | domain: config, errors, models, DB access, Redis, auth, credits, billing, AI providers | `src/config`, `src/db`, `src/lib/*`, `src/services/*`, `src/middleware/auth` |
| `crates/pen-server` | axum HTTP/WS server | `src/index.ts` + `src/routes/*` |
| `crates/pen-worker` | background jobs & crons | `src/workers/*`, `src/jobs/*`, `src/cron/*`, BullMQ |
| `migrations/` | SQL schema (hand-written from `prisma/schema.prisma`) | `prisma/schema.prisma` + Prisma CLI |
| `deploy/embeddings-schema.sql` | pgvector schema | `prisma/schema-embeddings.prisma` |

## Schema

- `migrations/0001_init.sql` — 12 enums, 32 tables, indexes. cuid() PKs become
  `text PRIMARY KEY` (app-generated), UUID PKs use `gen_random_uuid()`.
- `migrations/0002_extra_indexes.sql` — partial index added post-migration.
- `deploy/embeddings-schema.sql` — `rag_sources`, `rag_chunks`,
  `rag_chunk_sessions` + `vector(1536)` (pgvector), applied manually to the
  embeddings database.
- Applied at boot in development (`Db::migrate`); production applies them
  explicitly.

## HTTP surface (parity)

All former Express routes are mounted under the same paths (`routes/mod.rs`):

| Old (`src/routes`, mount) | New (`crates/pen-server/src/routes`) |
|---|---|
| `HealthController` (`/health`) | `routes/health.rs` |
| `AuthController` (`/api/auth`) | implicit — Clerk JWT verified by `middleware.rs` on every request |
| `UserController` (`/api/user`) | `routes/users.rs` |
| `WorkspaceController` (`/api/workspaces`) | `routes/workspaces.rs` |
| `ProjectController` (`/api/projects`) | `routes/projects.rs` |
| `PageController` (`/api/pages`) | `routes/pages.rs` |
| `ContentController` (`/api/content`, `/api/reorder`, `/api/dashboard-layout`) | `routes/content.rs` |
| `AiController` (`/api/ai`, `/api/chat`, `/api/assistant`) | `routes/ai.rs` |
| `QuizController` (`/api/quiz`, `/api/quiz/graphics`) | `routes/quiz.rs` |
| `ConversationController` (`/api/conversations`) | `routes/conversations.rs` |
| `BillingController` (`/api/billing`, `/api/limits`, `/api/ai-credits`, `/api/quiz-limits`, `/api/sync-limits`) | `routes/billing.rs`, `routes/limits.rs`, `routes/credits.rs` |
| `PaddleController` (`/api/paddle`) | `routes/paddle.rs` |
| `AgentController` (`/api/agents`, `/api/agent`) | `routes/agents.rs` |
| `AdminController` (`/api/admin`) | `routes/admin.rs` |
| `BetaController` (`/api/beta`) | `routes/beta.rs` |
| `UpdatesController` (`/api/updates`) | `routes/updates.rs` |
| `JobController` (`/api/jobs/:jobId`) | `routes/jobs.rs` |
| `UploadController` (`/api/upload`, `/api/pdf`) | TODO — see below |
| `FeedbackController` (`/api/feedback`) | TODO — trivial table insert |

## WebSocket endpoints (`ws.rs`)

| Endpoint | Status |
|---|---|
| `/ws/collaboration/:pageId` | ✅ Yjs sync (y-protocols wire format on `yrs`), Postgres snapshot persistence, in-memory doc map (single replica) |
| `/ws/save/:pageId` | ✅ BlockNote save channel (message auth) |
| `/ws/quiz-progress/:processId` | ✅ progress hub (server → client events) |

## Background jobs

The BullMQ queues (`src/workers/*`) are replaced by a Redis list/delayed-set
queue (`pen_core::redis::RedisStore::{enqueue,dequeue,promote_delayed}`),
driven by an in-process loop in `pen-server` (single-replica parity) and by the
dedicated `pen-worker` binary for heavier schedules (monthly reset, trash
purge, embeddings).

## Core behaviors ported

- **Auth** — Clerk JWT verification (JWKS cached 1h, `nbf`/`exp`, audience),
  token in header/cookie (`__session`) or query (WS), plus dev-only test-user
  headers. User provisioning on first request.
- **Impersonation** — `x-impersonation-token` (HS256, TTL-bounded), swaps the
  auth context and records `impersonated_by`; blocked on destructive routes.
- **Rate limiting** — Redis sliding window per scope (global/auth/ai/quiz/
  assistant), `Retry-After` on 429.
- **Credits** (`credits.rs`, `db/credits.rs`) — strict `modelId:thinkingLevel`
  gate, tier multipliers (eco/standard/premium/elite = 1/2/3/5), premium+elite
  daily limit, atomic deduct/refund.
- **Billing** (`billing.rs`) — Paddle HMAC-SHA256 raw-body signature
  (constant-time, 300s tolerance), idempotent webhook processing, checkout
  session + customer portal via Paddle REST.
- **AI** (`ai/*`) — 6 providers, 80 models, thinking levels → provider
  reasoning params, AI SDK UI-message-stream frames over SSE, failover chain,
  OpenAI embeddings (1536) + cosine similarity.
- **Quiz** (`routes/quiz.rs`) — AI generation (JSON-validated), mechanical
  grading, preset sequences (BREVET/BAC/PARTIELS), usage counters.
- **Deletion audit** — GDPR `DeletionAuditLog` entries on workspace/page purge
  (`db/pages.rs::purge_subtree`).

## Follow-up work (TODO)

These subsystems were present in the TypeScript tree but are intentionally not
part of this first Rust cut. Each is isolated behind a stable interface.

- **Quiz intelligence** (`src/lib/quizIntelligence/*`, `quizInsights.ts`,
  `quizThemeAnalysis.ts`, `weaknessDetection.ts`, `studyRecommendations.ts`,
  `exerciseGeneration.ts`) — statistical scoring, theme analysis, weakness
  detection, study recommendations. Ruled formulas in `lib/creditPricing.ts`
  are ported; the analytics engine is not.
- **RAG pipeline** (`src/lib/rag/*`, `src/lib/ai/generation.ts` semantic cache,
  `embedChunksJob`) — chunking, pgvector retrieval, semantic query cache. The
  schema (`deploy/embeddings-schema.sql`) and embeddings client
  (`ai/embeddings.rs`) are ported; the retrieval pipeline and worker jobs are
  not.
- **OCR** (`src/lib/ocr.ts`) — image/PDF text extraction used by the upload
  controller.
- **Upload controller** (`/api/upload`, `/api/pdf`) — multipart uploads,
  PDF-to-markdown via `unpdf`. The DB side (`mediaFile`) is ported.
- **Email templates** (`src/lib/emails/*`) — Resend send helpers exist in
  `pen_core::utils::email`; the branded HTML templates are not ported.
- **Page embedding worker** — `embed_page` jobs are consumed but only logged.

## Verification

- `cargo check/clippy/test/build` run in CI (`.github/workflows/ci.yml`) with
  error annotations on every push.
- The HTTP surface is parity-mounted; behavior differences are listed above.
- Migrations are hand-written from the Prisma schema (the Prisma schema engine
  could not run in the build environment) and validated by CI compile-time
  checks and manual review.
