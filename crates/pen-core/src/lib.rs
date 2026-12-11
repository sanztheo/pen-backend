//! pen-core — shared library for the Pennote backend (Rust rewrite).
//!
//! Mirrors the former TypeScript `src/` layout:
//! - `config`  ← `src/utils/config.ts`, `src/config/*`
//! - `error`   ← shared API error envelope
//! - `models`  ← Prisma domain models (`prisma/schema.prisma`)
//! - `db`      ← `src/lib/prisma*.ts` (sqlx pools, dual DB)
//! - `redis`   ← `src/lib/redis.ts`
//! - `utils`   ← `src/utils/*`, `src/lib/retry*.ts`
//!
//! Added in later phases: `auth`, `credits`, `billing`, `ai`, `jobs`.

pub mod ai;
pub mod auth;
pub mod billing;
pub mod config;
pub mod credits;
pub mod db;
pub mod error;
pub mod models;
pub mod redis;
pub mod utils;

pub use error::{ApiError, ApiResult};

pub const PKG_NAME: &str = env!("CARGO_PKG_NAME");
pub const PKG_VERSION: &str = env!("CARGO_PKG_VERSION");
