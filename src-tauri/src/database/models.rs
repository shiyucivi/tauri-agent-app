use crate::{agent::AgentEvent, context::Summary, session::Exchange};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use uuid::Uuid;

#[derive(Deserialize)]
pub(super) struct Identity {
    pub id: Uuid,
}

#[derive(Serialize, Deserialize)]
pub(crate) struct SessionInfo {
    pub id: Uuid,
    pub title: String,
    pub model: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct SessionList {
    pub user_id: Uuid,
    pub sessions: Vec<SessionInfo>,
}

#[derive(Serialize, Deserialize)]
pub(crate) struct SavedExchange {
    #[serde(skip_serializing)]
    pub(super) position: usize,
    #[serde(flatten)]
    pub pair: Exchange,
    pub events: Vec<Value>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Conversation {
    pub exchanges: Vec<SavedExchange>,
    pub(super) exchange_count: usize,
    #[serde(deserialize_with = "read_summary")]
    pub summary: Option<Summary>,
}

// A cache written by an older version must not make the original conversation unreadable.
fn read_summary<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<Summary>, D::Error> {
    Ok(serde_json::from_value(Value::deserialize(d)?).ok())
}

#[derive(Serialize)]
pub(crate) struct AppendExchange<'a> {
    pub position: usize,
    pub model: &'a str,
    #[serde(flatten)]
    pub pair: &'a Exchange,
    pub events: &'a [AgentEvent],
    pub summary: Option<Summary>,
}
