use super::AgentError;
use uuid::Uuid;

/// Metadata only. Arguments, answers and tool outputs can contain private file contents.
#[derive(Clone, Debug)]
pub enum AgentEvent {
    RunStarted {
        run_id: Uuid,
    },
    RoundStarted {
        run_id: Uuid,
        round: usize,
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
        tracing::info!(?event, "Agent");
    }
}
