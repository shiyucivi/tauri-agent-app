use super::AgentError;
use uuid::Uuid;

/// TextDelta contains model output. Tool arguments and results stay private.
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
    },
    /// The model finished this round. Its requested tools have not run yet.
    RoundCompleted {
        run_id: Uuid,
        round: usize,
        tool_calls: usize,
    },
    ToolCallStarted {
        run_id: Uuid,
        round: usize,
        call_id: String,
        name: String,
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
        // A model may quote private file contents. Only explicit consumers display text.
        if !matches!(event, AgentEvent::TextDelta { .. }) {
            tracing::info!(?event, "Agent");
        }
    }
}
