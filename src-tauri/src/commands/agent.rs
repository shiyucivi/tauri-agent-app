//! Run and cancel Agent tasks, committing successful turns after the server acknowledges them.
mod events;

use super::{ModelState, state::validate_desktop_model};
use crate::{
    agent::{AgentConfig, AgentEvent, AgentRequest, AgentRuntime},
    database::AppendExchange,
    session::Exchange,
    tools::{ToolRegistry, calculator::Calculator},
};
use events::TauriEventSink;
use std::sync::Arc;
use tauri::{
    State, Webview,
    ipc::{Channel, InvokeError},
};
use uuid::Uuid;

#[tauri::command]
pub(crate) async fn agent_run(
    state: State<'_, ModelState>,
    webview: Webview,
    session_id: Option<Uuid>,
    model: String,
    message: String,
    on_event: Channel<AgentEvent>,
) -> Result<Option<String>, InvokeError> {
    state
        .run_agent(
            webview.label(),
            session_id,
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
        request: AgentRequest,
        channel: Channel<AgentEvent>,
    ) -> Result<Option<String>, InvokeError> {
        validate_desktop_model(&request.model)?;
        let mut adapter = self.endpoint()?.adapter.clone();
        let (turn, database) = self.begin_turn(label, session_id)?;
        let cancellation = turn
            .as_ref()
            .map(|turn| turn.cancellation())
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
        let result = agent
            .run_with_history(request, history, cancellation, &sink)
            .await;
        // Once generation ends, a late stop must not interrupt the database commit.
        drop(registration);
        let events = sink.finish(result.as_ref().ok().map(|result| result.rounds))?;
        if let (Some(turn), Some(session_id), Ok(result)) = (turn, session_id, &result) {
            let pair = Exchange {
                user: message,
                assistant: result.answer.clone(),
            };
            if let Some(database) = database {
                if turn.cancellation().is_cancelled() {
                    return Ok(None);
                }
                // Keep the turn lock until the server confirms the transaction.
                database
                    .append_exchange(
                        session_id,
                        AppendExchange {
                            position: turn.history().len(),
                            model: &model,
                            pair: &pair,
                            events: &events,
                            summary: turn.summary.snapshot(),
                        },
                    )
                    .await
                    .map_err(InvokeError::from)?;
            }
            if !turn.commit(pair.user, pair.assistant) {
                return Ok(None);
            }
        }
        // The channel carries the terminal status. Only success has an authoritative final text.
        Ok(result.ok().map(|result| result.answer))
    }
}
