//! Authenticated access to the app server. Resource modules extend the same client.
mod client;
mod history;
mod models;

pub(crate) use client::DatabaseClient;
pub(crate) use models::{AppendExchange, SavedExchange, SessionInfo};
