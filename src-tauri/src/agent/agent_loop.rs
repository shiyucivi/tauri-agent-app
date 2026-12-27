use super::{
    AgentError, AgentEvent, AgentEventSink, AgentRequest, AgentResult, AgentRuntime, ModelEvent,
    ModelEventSink,
};
use crate::session::Exchange;
use crate::tools::ToolRegistry;
use std::collections::HashSet;
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

struct RoundEventSink<'a> {
    run_id: Uuid,
    round: usize,
    events: &'a dyn AgentEventSink,
    tools: &'a ToolRegistry,
    cancellation: &'a CancellationToken,
}

impl ModelEventSink for RoundEventSink<'_> {
    fn emit(&self, event: ModelEvent) {
        if self.cancellation.is_cancelled() {
            return;
        }
        let run_id = self.run_id;
        let round = self.round;
        self.events.emit(match event {
            ModelEvent::TextDelta { content } if !content.is_empty() => AgentEvent::TextDelta {
                run_id,
                round,
                content,
            },
            ModelEvent::ToolCallStarted { call_id, name } => AgentEvent::ToolCallGenerating {
                run_id,
                round,
                call_id,
                name,
            },
            ModelEvent::ToolCallReady { call } => AgentEvent::ToolCallReady {
                run_id,
                round,
                arguments: self.tools.display_arguments(&call),
                call_id: call.call_id,
                name: call.name,
            },
            ModelEvent::TextDelta { .. } | ModelEvent::ToolCallArgumentsDelta { .. } => return,
        });
    }
}

pub(super) async fn run(
    runtime: &AgentRuntime,
    request: AgentRequest,
    history: &[Exchange],
    run_id: Uuid,
    started: Instant,
    cancellation: &CancellationToken,
    events: &dyn AgentEventSink,
) -> Result<AgentResult, AgentError> {
    if request.model.trim().is_empty() || request.message.trim().is_empty() {
        return Err(AgentError::InvalidRequest);
    }
    let config = &runtime.config;
    // An immediately-ready model or tool can complete without yielding to the outer select.
    let check_active = || {
        if cancellation.is_cancelled() {
            Err(AgentError::Cancelled)
        } else {
            Ok(())
        }
    };
    check_active()?;
    let mut model = runtime.model.start(&request, &runtime.tools, history)?;
    let mut outputs = Vec::new();
    let mut seen = HashSet::new();
    let mut usage = None;
    let mut reported_rounds = 0;
    let mut summary_usage = crate::context::SummaryUsage::default();
    for round in 1..=config.max_rounds {
        check_active()?;
        events.emit(AgentEvent::RoundStarted { run_id, round });
        check_active()?;
        let round_events = RoundEventSink {
            run_id,
            round,
            events,
            tools: &runtime.tools,
            cancellation,
        };
        let turn = model.next(outputs, &round_events).await;
        check_active()?;
        let turn = turn?;
        if let Some(context) = turn.context {
            summary_usage += context.summary_usage;
        }
        if let Some(tokens) = turn.usage {
            *usage.get_or_insert_default() += tokens;
            reported_rounds += 1;
        }
        events.emit(AgentEvent::RoundCompleted {
            run_id,
            round,
            tool_calls: turn.tool_calls.len(),
            usage: turn.usage,
            context: turn.context,
        });
        check_active()?;
        if turn.tool_calls.is_empty() {
            let answer = turn
                .text
                .filter(|s| !s.trim().is_empty())
                .ok_or(AgentError::EmptyAnswer)?;
            return Ok(AgentResult {
                run_id,
                answer,
                rounds: round,
                tool_calls: seen.len(),
                elapsed: started.elapsed(),
                usage,
                reported_rounds,
                summary_usage,
            });
        }
        if round == config.max_rounds {
            return Err(AgentError::MaxRoundsExceeded);
        }
        // Validate the whole batch before allowing any side effects.
        if turn.tool_calls.len() > config.max_tool_calls - seen.len() {
            return Err(AgentError::MaxToolCallsExceeded);
        }
        for call in &turn.tool_calls {
            if call.call_id.trim().is_empty()
                || call.name.trim().is_empty()
                || !seen.insert(call.call_id.clone())
            {
                return Err(AgentError::Protocol);
            }
        }
        outputs = Vec::with_capacity(turn.tool_calls.len());
        for call in turn.tool_calls {
            check_active()?;
            let name = call.name.clone();
            events.emit(AgentEvent::ToolCallStarted {
                run_id,
                round,
                call_id: call.call_id.clone(),
                name: name.clone(),
                arguments: runtime.tools.display_arguments(&call),
            });
            check_active()?;
            let output = runtime.tools.execute(call).await;
            events.emit(AgentEvent::ToolCallFinished {
                run_id,
                round,
                call_id: output.call_id.clone(),
                name,
                success: output.result.success,
            });
            outputs.push(output);
        }
    }
    Err(AgentError::MaxRoundsExceeded)
}
