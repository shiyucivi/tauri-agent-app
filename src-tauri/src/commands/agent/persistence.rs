use crate::{
    agent::{AgentError, AgentEvent, AgentResult},
    database::{CommitRun, RunStatus},
    session::SessionTurn,
};
use std::time::{Instant, SystemTime, UNIX_EPOCH};
use uuid::Uuid;

pub(super) struct RunStart {
    pub id: Uuid,
    wall_ms: u64,
    clock: Instant,
}

impl RunStart {
    pub fn now() -> Self {
        Self {
            id: Uuid::new_v4(),
            wall_ms: SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_millis() as u64,
            clock: Instant::now(),
        }
    }

    pub fn finish<'a>(
        self,
        turn: &SessionTurn,
        model: &'a str,
        user: &'a str,
        events: &'a [AgentEvent],
        result: &'a Result<AgentResult, AgentError>,
    ) -> CommitRun<'a> {
        let (status, assistant, error_code, summary) = match result {
            Ok(answer) => (
                RunStatus::Succeeded,
                Some(answer.answer.as_str()),
                None,
                turn.summary.snapshot(),
            ),
            Err(AgentError::Cancelled) => (RunStatus::Cancelled, None, None, None),
            Err(error) => (RunStatus::Failed, None, Some(*error), None),
        };
        CommitRun {
            exchange_id: turn.target(),
            run_id: self.id,
            expected_revision: turn.revision(),
            started_at_ms: self.wall_ms,
            duration_ms: self.clock.elapsed().as_millis() as u64,
            model,
            user,
            status,
            assistant,
            error_code,
            events,
            summary,
        }
    }
}
