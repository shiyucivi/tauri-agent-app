//! In-memory conversations. Only completed user/assistant pairs cross run boundaries.
mod manager;
mod types;

pub use manager::{SessionManager, SessionTurn};
pub use types::{Exchange, SessionError};
