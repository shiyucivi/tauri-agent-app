use super::{
    AgentConfig, AgentError, AgentEvent, AgentEventSink, AgentModel, AgentRequest, AgentResult,
    agent_loop,
};
use crate::session::Exchange;
use crate::tools::ToolRegistry;
use std::sync::Arc;
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

pub struct AgentRuntime {
    pub(super) model: Arc<dyn AgentModel>,
    pub(super) tools: ToolRegistry,
    pub(super) config: AgentConfig,
}

impl AgentRuntime {
    pub fn new(model: Arc<dyn AgentModel>, tools: ToolRegistry, config: AgentConfig) -> Self {
        Self {
            model,
            tools,
            config,
        }
    }

    pub async fn run(
        &self,
        request: AgentRequest,
        cancellation: CancellationToken,
        events: &dyn AgentEventSink,
    ) -> Result<AgentResult, AgentError> {
        self.run_with_history(request, &[], cancellation, events)
            .await
    }

    pub async fn run_with_history(
        &self,
        request: AgentRequest,
        history: &[Exchange],
        cancellation: CancellationToken,
        events: &dyn AgentEventSink,
    ) -> Result<AgentResult, AgentError> {
        self.run_with_id(Uuid::new_v4(), request, history, cancellation, events)
            .await
    }

    // Allocate the ID before validation so even a zero-round failure can be persisted.
    pub(crate) async fn run_with_id(
        &self,
        run_id: Uuid,
        request: AgentRequest,
        history: &[Exchange],
        cancellation: CancellationToken,
        events: &dyn AgentEventSink,
    ) -> Result<AgentResult, AgentError> {
        let started = Instant::now();
        events.emit(AgentEvent::RunStarted { run_id });
        let result = tokio::select! {
            biased;
            _ = cancellation.cancelled() => Err(AgentError::Cancelled),
            result = agent_loop::run(self, request, history, run_id, started, &cancellation, events) => result,
        };
        // All exit paths converge here, including validation and model startup errors.
        events.emit(match &result {
            Ok(result) => AgentEvent::RunCompleted {
                run_id,
                rounds: result.rounds,
                tool_calls: result.tool_calls,
            },
            Err(AgentError::Cancelled) => AgentEvent::RunCancelled { run_id },
            Err(error) => AgentEvent::RunFailed {
                run_id,
                error: *error,
            },
        });
        result
    }
}
