//! Domain models — Rust port of the Prisma schema (`prisma/schema.prisma`).
//!
//! JSON wire format keeps the camelCase shape of the former Prisma client.

pub mod ai;
pub mod billing;
pub mod page;
pub mod quiz;
pub mod user;
pub mod workspace;

pub use ai::*;
pub use billing::*;
pub use page::*;
pub use quiz::*;
pub use user::*;
pub use workspace::*;
