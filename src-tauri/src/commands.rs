use std::collections::{HashMap, hash_map::Entry};
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
};

use anyhow::{Context, ensure};
use async_openai::{Client, config::OpenAIConfig, error::OpenAIError};
use futures::StreamExt;
use serde::Serialize;
use tauri::ipc::{Channel, InvokeError};
use tauri::{State, Webview};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use crate::{
    agent::{
        AgentConfig, AgentEvent, AgentEventSink, AgentRequest, AgentRuntime, ResponsesAdapter,
    },
    api_config::ApiConfig,
    llm,
    session::SessionManager,
    tools::{ToolRegistry, calculator::Calculator},
};
use llm::responses_stream::ResponseStreamCancelled;

pub(crate) struct ModelState {
    pub(crate) sessions: SessionManager,
    endpoint: Result<ModelEndpoint, String>,
    active_streams: Mutex<HashMap<(String, u32), CancellationToken>>,
}

struct ModelEndpoint {
    client: Client<OpenAIConfig>,
    config: ApiConfig,
    adapter: ResponsesAdapter,
}

impl ModelState {
    pub(crate) fn new(config: ApiConfig) -> Self {
        let endpoint = config
            .create_client()
            .map(|client| {
                let adapter = ResponsesAdapter::new(client.clone(), config.clone());
                ModelEndpoint {
                    client,
                    config,
                    adapter,
                }
            })
            .map_err(|error| {
                format!("请检查 src-tauri/src/model_constants.local.rs 中的模型配置。{error}")
            });
        Self {
            sessions: SessionManager::default(),
            endpoint,
            active_streams: Mutex::default(),
        }
    }

    fn endpoint(&self) -> Result<&ModelEndpoint, InvokeError> {
        self.endpoint
            .as_ref()
            .map_err(|error| InvokeError::from(error.clone()))
    }

    fn register_stream(
        &self,
        id: (String, u32),
        token: CancellationToken,
    ) -> Result<(), InvokeError> {
        match self.active_streams.lock().unwrap().entry(id) {
            Entry::Vacant(entry) => {
                entry.insert(token);
                Ok(())
            }
            Entry::Occupied(_) => Err(InvokeError::from("The response channel is already in use.")),
        }
    }

    fn cancel_stream(&self, label: &str, channel_id: u32) {
        let id = (label.to_owned(), channel_id);
        if let Some(token) = self.active_streams.lock().unwrap().get(&id) {
            token.cancel();
        }
    }

    async fn run_agent(
        &self,
        label: &str,
        session_id: Option<Uuid>,
        request: AgentRequest,
        channel: Channel<AgentEvent>,
    ) -> Result<Option<String>, InvokeError> {
        validate_desktop_model(&request.model)?;
        let mut adapter = self.endpoint()?.adapter.clone();
        let turn = session_id
            .map(|id| self.sessions.begin(label, id))
            .transpose()
            .map_err(|error| InvokeError::from(error.to_string()))?;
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
        let id = (label.to_owned(), channel.id());
        self.register_stream(id.clone(), cancellation.clone())?;
        let sink = TauriEventSink {
            channel,
            cancellation: cancellation.clone(),
            disconnected: AtomicBool::new(false),
        };
        let history = turn.as_ref().map_or(&[][..], |turn| turn.history());
        let message = request.message.trim().to_owned();
        let result = agent
            .run_with_history(request, history, cancellation, &sink)
            .await;
        self.active_streams.lock().unwrap().remove(&id);
        if sink.disconnected.into_inner() {
            return Err(InvokeError::from("无法向聊天窗口发送 Agent 事件。"));
        }
        if let (Some(turn), Ok(result)) = (turn, &result)
            && !turn.commit(message, result.answer.clone())
        {
            return Ok(None);
        }
        // The channel carries the terminal status. Only success has an authoritative final text.
        Ok(result.ok().map(|result| result.answer))
    }
}

struct TauriEventSink {
    channel: Channel<AgentEvent>,
    cancellation: CancellationToken,
    disconnected: AtomicBool,
}

impl AgentEventSink for TauriEventSink {
    fn emit(&self, event: AgentEvent) {
        if !self.disconnected.load(Ordering::Relaxed) && self.channel.send(event).is_err() {
            self.disconnected.store(true, Ordering::Relaxed);
            self.cancellation.cancel();
        }
    }
}

#[tauri::command]
pub(crate) fn session_create(state: State<'_, ModelState>, webview: Webview) -> Uuid {
    state.sessions.create(webview.label())
}

#[tauri::command]
pub(crate) fn session_delete(
    state: State<'_, ModelState>,
    webview: Webview,
    session_id: Uuid,
) -> bool {
    state.sessions.delete(webview.label(), session_id)
}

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
    state.cancel_stream(webview.label(), channel_id);
}

#[derive(Clone, Serialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub(crate) enum ResponseStreamEvent {
    Started,
    Delta { content: String },
    Done,
    Cancelled,
    Error { message: String },
}

#[tauri::command]
pub(crate) async fn response_text(
    state: State<'_, ModelState>,
    model: String,
    message: String,
) -> Result<String, InvokeError> {
    validate_desktop_model(&model)?;
    let endpoint = state.endpoint()?;
    llm::responses::response_text(&endpoint.client, &endpoint.config, &model, &message)
        .await
        .map_err(|error| InvokeError::from(error.to_string()))
}

#[tauri::command]
pub(crate) async fn response_stream(
    state: State<'_, ModelState>,
    webview: Webview,
    model: String,
    message: String,
    on_event: Channel<ResponseStreamEvent>,
) -> Result<(), InvokeError> {
    validate_desktop_model(&model)?;
    let endpoint = state.endpoint()?;
    let id = (webview.label().to_owned(), on_event.id());
    let cancellation = CancellationToken::new();
    state.register_stream(id.clone(), cancellation.clone())?;
    let result = match on_event.send(ResponseStreamEvent::Started) {
        Ok(()) => {
            send_response_stream(
                &endpoint.client,
                &endpoint.config,
                &model,
                &message,
                on_event,
                cancellation,
            )
            .await
        }
        Err(_) => Err(InvokeError::from(
            "Failed to send the model response to the UI.",
        )),
    };
    state.active_streams.lock().unwrap().remove(&id);
    result
}

#[tauri::command]
pub(crate) fn cancel_response_stream(
    state: State<'_, ModelState>,
    webview: Webview,
    channel_id: u32,
) {
    state.cancel_stream(webview.label(), channel_id);
}

fn validate_desktop_model(model: &str) -> Result<(), InvokeError> {
    match model {
        "qwen3.8-flash" | "qwen3.8-max" => Ok(()),
        _ => Err(InvokeError::from("请选择可用的模型。")),
    }
}

async fn send_response_stream(
    client: &Client<OpenAIConfig>,
    config: &ApiConfig,
    model: &str,
    message: &str,
    on_event: Channel<ResponseStreamEvent>,
    cancellation: CancellationToken,
) -> Result<(), InvokeError> {
    let result = async {
        let stream =
            llm::responses_stream::response_stream(client, config, model, message, cancellation)
                .await?;
        futures::pin_mut!(stream);
        let mut has_text = false;
        while let Some(chunk) = stream.next().await {
            let content = chunk?;
            if content.is_empty() {
                continue;
            }
            has_text |= !content.trim().is_empty();
            on_event
                .send(ResponseStreamEvent::Delta { content })
                .context("Failed to send the model response to the UI.")?;
        }
        ensure!(has_text, "The model returned no text.");
        Ok::<_, anyhow::Error>(())
    }
    .await;

    let event = match result {
        Ok(()) => ResponseStreamEvent::Done,
        Err(error) if error.is::<ResponseStreamCancelled>() => ResponseStreamEvent::Cancelled,
        Err(error) => {
            let message = public_error(&error);
            tracing::warn!("{message}");
            ResponseStreamEvent::Error { message }
        }
    };
    on_event
        .send(event)
        .map_err(|_| InvokeError::from("Failed to send the model response to the UI."))
}

fn public_error(error: &anyhow::Error) -> String {
    match error.downcast_ref::<OpenAIError>() {
        Some(OpenAIError::ApiError(error)) => format!(
            "Model API error (HTTP {}). Check model settings, quota, or service status.",
            error.status_code.as_u16()
        ),
        Some(OpenAIError::JSONDeserialize(..)) => {
            "Model API response format is not OpenAI-compatible.".into()
        }
        Some(OpenAIError::Reqwest(_)) => {
            "Cannot connect to the model API. Check the URL and network.".into()
        }
        Some(OpenAIError::StreamError(_)) => {
            "Model response stream interrupted. Check the network and retry.".into()
        }
        Some(_) => "Model request failed. Check the configuration and retry.".into(),
        None => error.to_string(),
    }
}

#[cfg(test)]
mod tests;
