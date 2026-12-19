use super::{AgentError, AgentRequest};
use crate::tools::{ToolCall, ToolOutput, ToolRegistry};

#[derive(Clone, Debug)]
pub struct ModelTurn {
    pub text: Option<String>,
    pub tool_calls: Vec<ToolCall>,
}

#[derive(Clone, Debug)]
pub enum ModelEvent {
    TextDelta {
        content: String,
    },
    /// The model started generating a call. Only ModelTurn authorizes dispatch.
    ToolCallStarted {
        call_id: String,
        name: String,
    },
    /// Private model data, never forwarded to the UI or tracing sink.
    ToolCallArgumentsDelta {
        call_id: String,
        delta: String,
    },
    ToolCallReady {
        call: ToolCall,
    },
}

/// Receives incremental output while ModelRun::next is still in progress.
pub trait ModelEventSink: Send + Sync {
    fn emit(&self, event: ModelEvent);
}

/// The shared model creates a fresh conversation for every task.
pub trait AgentModel: Send + Sync {
    fn start(
        &self,
        request: &AgentRequest,
        tools: &ToolRegistry,
    ) -> Result<Box<dyn ModelRun>, AgentError>;
}

#[async_trait::async_trait]
pub trait ModelRun: Send {
    /// The first round has no tool outputs. Later rounds receive the previous batch in order.
    /// Emit text and tool previews as they arrive and return the complete turn exactly once.
    async fn next(
        &mut self,
        outputs: Vec<ToolOutput>,
        events: &dyn ModelEventSink,
    ) -> Result<ModelTurn, AgentError>;
}
