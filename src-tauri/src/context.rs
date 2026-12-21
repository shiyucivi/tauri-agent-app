//! A per-run window over immutable session history. Estimates guide selection only.
mod builder;
mod token_counter;

pub(crate) use builder::ContextWindow;
pub use builder::{ContextConfig, ContextStats};
pub use token_counter::{TokenUsage, estimate_tokens};
