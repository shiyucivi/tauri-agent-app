//! A per-run window over immutable session history. Estimates guide selection only.
mod builder;
mod compressor;
mod token_counter;

pub(crate) use builder::ContextWindow;
pub use builder::{ContextConfig, ContextStats};
pub use compressor::SummaryUsage;
pub(crate) use compressor::{Compressor, Summary, SummaryCache, usage};
pub use token_counter::{TokenUsage, estimate_tokens};
