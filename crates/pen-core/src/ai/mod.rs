//! AI layer — providers, streaming, model catalog, embeddings.

pub mod embeddings;
pub mod models;
pub mod providers;
pub mod stream;

pub use models::{find_selectable_model, models_for_plan, selectable_models, SelectableModel};
pub use providers::{ChatMessage, CompletionParams, ProviderRegistry};
pub use stream::chat_completion_stream;
