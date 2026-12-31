//! Run and cancel Agent tasks, persisting each terminal outcome before releasing the turn.
mod events;
mod persistence;

use super::{ModelState, state::validate_desktop_model};
use crate::{
    agent::{AgentConfig, AgentEvent, AgentRequest, AgentRuntime},
    session::LastExchange,
    tools::{ToolRegistry, calculator::Calculator},
};
use events::TauriEventSink;
use std::sync::Arc;
use tauri::{
    State, Webview,
    ipc::{Channel, InvokeError},
};
use uuid::Uuid;

#[derive(Debug, serde::Serialize)]
pub(crate) struct RunOutcome {
    pub(super) answer: Option<String>,
    pub(super) saved: Option<SavedRun>,
}

#[derive(Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct SavedRun {
    pub exchange_id: Uuid,
    pub run_id: Uuid,
    pub duration_ms: u64,
}

#[tauri::command]
pub(crate) async fn agent_run(
    state: State<'_, ModelState>,
    webview: Webview,
    session_id: Option<Uuid>,
    retry_run_id: Option<Uuid>,
    model: String,
    message: String,
    on_event: Channel<AgentEvent>,
) -> Result<RunOutcome, InvokeError> {
    state
        .run_agent(
            webview.label(),
            session_id,
            retry_run_id,
            AgentRequest { model, message },
            on_event,
        )
        .await
}

#[tauri::command]
pub(crate) fn agent_cancel(state: State<'_, ModelState>, webview: Webview, channel_id: u32) {
    state.streams.cancel(webview.label(), channel_id);
}

impl ModelState {
    pub(super) async fn run_agent(
        &self,
        label: &str,
        session_id: Option<Uuid>,
        retry_run_id: Option<Uuid>,
        request: AgentRequest,
        channel: Channel<AgentEvent>,
    ) -> Result<RunOutcome, InvokeError> {
        validate_desktop_model(&request.model)?;
        let mut adapter = self.endpoint()?.adapter.clone();
        let (mut turn, database) = self.begin_turn(label, session_id)?;
        if let Some(displayed) = retry_run_id {
            turn.as_mut()
                .ok_or("没有可重试的会话。")?
                .prepare_retry(displayed, Some(request.message.trim()))?;
        }
        let cancellation = turn
            .as_ref()
            .map(|turn| turn.cancellation().child_token())
            .unwrap_or_default();
        if let Some(turn) = &turn {
            adapter = adapter.with_session_cache(turn.summary.clone());
        }
        let mut tools = ToolRegistry::new();
        tools.register(Calculator).expect("unique desktop tool");
        let agent = AgentRuntime::new(Arc::new(adapter), tools, AgentConfig::default());
        let registration = self
            .streams
            .register(label, channel.id(), cancellation.clone())?;
        let sink = TauriEventSink::new(channel, cancellation.clone(), database.is_some());
        let history = turn.as_ref().map_or(&[][..], |turn| turn.history());
        let message = request.message.trim().to_owned();
        let model = request.model.clone();
        let run = persistence::RunStart::now();
        let result = agent
            .run_with_id(run.id, request, history, cancellation, &sink)
            .await;
        // Once generation ends, a late stop must not interrupt the database commit.
        drop(registration);
        let events = sink.finish(result.as_ref().ok().map(|result| result.rounds))?;
        let mut saved = None;
        if let (Some(mut turn), Some(id)) = (turn, session_id) {
            // Stop cancels only the child task. A closed session invalidates the turn itself.
            if turn.cancellation().is_cancelled() {
                return Ok(RunOutcome {
                    answer: None,
                    saved: None,
                });
            }
            if let Some(database) = database {
                let record = run.finish(&turn, &model, &message, &events, &result);
                let ack = database
                    .commit_run(id, turn.position(), &record)
                    .await
                    .map_err(InvokeError::from)?;
                saved = Some(SavedRun {
                    exchange_id: ack.exchange_id,
                    run_id: ack.run_id,
                    duration_ms: record.duration_ms,
                });
                turn.acknowledge(
                    ack.revision,
                    LastExchange {
                        id: ack.exchange_id,
                        run_id: ack.run_id,
                        user: message.clone(),
                        answered: result.is_ok(),
                    },
                );
            }
            if let Ok(answer) = &result {
                if !turn.commit(message, answer.answer.clone()) {
                    return Ok(RunOutcome {
                        answer: None,
                        saved: None,
                    });
                }
            }
        }
        // The channel carries the terminal status. Only success has an authoritative final text.
        Ok(RunOutcome {
            answer: result.ok().map(|result| result.answer),
            saved,
        })
    }
}
