use crate::{
    agent::{AgentError, AgentEvent},
    context::Summary,
    session::Exchange,
};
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

#[derive(Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub(crate) enum RunStatus {
    Succeeded,
    Failed,
    Cancelled,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SavedExchange {
    #[serde(skip_serializing)]
    pub(super) position: usize,
    pub exchange_id: Uuid,
    pub run_id: Uuid,
    pub model: String,
    pub user: String,
    pub status: RunStatus,
    pub assistant: Option<String>,
    pub error_code: Option<AgentError>,
    pub metrics: RunMetrics,
    #[serde(default)]
    pub versions: Vec<AnswerVersion>,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct AnswerVersion {
    pub run_id: Uuid,
    pub model: String,
}

#[derive(Deserialize)]
pub(crate) struct Selection {
    pub revision: u64,
    pub exchange: SavedExchange,
}

impl SavedExchange {
    pub(crate) fn context_pair(&self) -> Option<Exchange> {
        if self.status != RunStatus::Succeeded {
            return None;
        }
        Some(Exchange {
            user: self.user.clone(),
            assistant: self.assistant.clone()?,
        })
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Conversation {
    pub revision: u64,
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
#[serde(rename_all = "camelCase")]
pub(crate) struct CommitRun<'a> {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub exchange_id: Option<Uuid>,
    pub expected_revision: u64,
    pub run_id: Uuid,
    pub started_at_ms: u64,
    pub duration_ms: u64,
    pub model: &'a str,
    pub user: &'a str,
    pub status: RunStatus,
    pub assistant: Option<&'a str>,
    pub error_code: Option<AgentError>,
    pub events: &'a [AgentEvent],
    pub summary: Option<Summary>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct RunReceipt {
    pub run_id: Uuid,
    pub exchange_id: Uuid,
    pub position: usize,
    pub revision: u64,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct RunMetrics {
    pub rounds: Option<u32>,
    pub tool_calls: Option<u32>,
    pub usage: Option<Value>,
    pub duration_ms: Option<u64>,
    pub started_at: Option<String>,
    pub finished_at: Option<String>,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct RunInfo {
    pub run_id: Uuid,
    pub attempt: u32,
    pub model: String,
    pub status: RunStatus,
    pub selected: bool,
    pub error_code: Option<AgentError>,
    pub metrics: RunMetrics,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct RunDetail {
    #[serde(flatten)]
    pub run: RunInfo,
    pub exchange_id: Uuid,
    pub assistant: Option<String>,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct EventPage {
    pub run_id: Uuid,
    pub next_cursor: Option<i32>,
    pub events: Vec<Value>,
}
