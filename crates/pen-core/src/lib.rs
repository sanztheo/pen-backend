//! pen-core — shared library for the Pennote backend (Rust rewrite).
//!
//! Mirrors the former TypeScript `src/` layout:
//! - `config`  ← `src/utils/config.ts`, `src/config/*`
//! - `error`   ← shared API error envelope
//! - `models`  ← Prisma domain models
//! - `db`      ← `src/lib/prisma*.ts` (sqlx pools, dual DB)
//! - `redis`   ← `src/lib/redis.ts`
//! - `auth`    ← `src/services/auth.ts`, `src/middlewares/auth.ts`
//! - `middleware` ← `src/middlewares/*`
//! - `ai`      ← `src/services/ai/*`, `src/config/providers.ts`
//! - `billing` ← `src/services/billing/*`, `src/config/paddle.ts`
//! - `credits` ← `src/services/credits/*`
//! - `jobs`    ← `src/lib/queues.ts`, `src/workers/*`

pub mod config;
pub mod error;

pub use error::{ApiError, ApiResult};

pub const PKG_NAME: &str = env!("CARGO_PKG_NAME");
pub const PKG_VERSION: &str = env!("CARGO_PKG_VERSION");
