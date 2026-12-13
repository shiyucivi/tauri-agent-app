use super::{AgentError, AgentRequest};
use crate::tools::{ToolCall, ToolDefinition, ToolOutput};

#[derive(Clone, Debug)]
pub struct ModelTurn {
    pub text: Option<String>,
    pub tool_calls: Vec<ToolCall>,
}

/// The shared model creates a fresh conversation for every task.
pub trait AgentModel: Send + Sync {
    fn start(
        &self,
        request: &AgentRequest,
        tools: &[ToolDefinition],
    ) -> Result<Box<dyn ModelRun>, AgentError>;
}

#[async_trait::async_trait]
pub trait ModelRun: Send {
    /// Empty on the first round, then all results from the preceding round in order.
    async fn next(&mut self, outputs: Vec<ToolOutput>) -> Result<ModelTurn, AgentError>;
}
