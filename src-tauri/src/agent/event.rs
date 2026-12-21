use super::AgentError;
use crate::context::{ContextStats, TokenUsage};
use uuid::Uuid;

/// Only tool-approved argument fields are exposed. Results stay private.
#[derive(Clone, Debug, serde::Serialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum AgentEvent {
    RunStarted {
        run_id: Uuid,
    },
    RoundStarted {
        run_id: Uuid,
        round: usize,
    },
    TextDelta {
        run_id: Uuid,
        round: usize,
        content: String,
    },
    /// The model is generating the arguments for a potential call.
    ToolCallGenerating {
        run_id: Uuid,
        round: usize,
        call_id: String,
        name: String,
    },
    /// Arguments have arrived. Execution still requires a completed, validated turn.
    ToolCallReady {
        run_id: Uuid,
        round: usize,
        call_id: String,
        name: String,
        arguments: Option<serde_json::Value>,
    },
    /// The model finished this round. Its requested tools have not run yet.
    RoundCompleted {
        run_id: Uuid,
        round: usize,
        tool_calls: usize,
        usage: Option<TokenUsage>,
        context: Option<ContextStats>,
    },
    ToolCallStarted {
        run_id: Uuid,
        round: usize,
        call_id: String,
        name: String,
        arguments: Option<serde_json::Value>,
    },
    ToolCallFinished {
        run_id: Uuid,
        round: usize,
        call_id: String,
        name: String,
        success: bool,
    },
    RunCompleted {
        run_id: Uuid,
        rounds: usize,
        tool_calls: usize,
    },
    RunFailed {
        run_id: Uuid,
        error: AgentError,
    },
    RunCancelled {
        run_id: Uuid,
    },
}

/// Sinks should return immediately so they don't block the agent task.
pub trait AgentEventSink: Send + Sync {
    fn emit(&self, event: AgentEvent);
}

pub struct TracingEventSink;

impl AgentEventSink for TracingEventSink {
    fn emit(&self, event: AgentEvent) {
        // Keep text and displayed arguments out of default logs.
        match event {
            AgentEvent::TextDelta { .. } => {}
            AgentEvent::ToolCallReady {
                run_id,
                round,
                call_id,
                name,
                ..
            } => {
                tracing::info!(%run_id, round, %call_id, %name, "ToolCallReady");
            }
            AgentEvent::ToolCallStarted {
                run_id,
                round,
                call_id,
                name,
                ..
            } => {
                tracing::info!(%run_id, round, %call_id, %name, "ToolCallStarted");
            }
            _ => tracing::info!(?event, "Agent"),
        }
    }
}
