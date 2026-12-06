use std::time::Duration;

use anyhow::{Context, ensure};
use async_openai::{Client, config::OpenAIConfig, error::OpenAIError};
use futures::StreamExt;
use serde::Serialize;
use tauri::State;
use tauri::ipc::{Channel, InvokeError};

use crate::{api_config::ApiConfig, llm};

pub(crate) struct ModelState {
    endpoint: Result<ModelEndpoint, String>,
}

struct ModelEndpoint {
    client: Client<OpenAIConfig>,
    config: ApiConfig,
}

impl ModelState {
    pub(crate) fn new(config: ApiConfig) -> Self {
        let endpoint = config
            .create_client()
            .map(|client| ModelEndpoint { client, config })
            .map_err(|error| {
                format!("请检查 src-tauri/src/model_constants.local.rs 中的模型配置。{error}")
            });
        Self { endpoint }
    }

    fn endpoint(&self) -> Result<&ModelEndpoint, InvokeError> {
        self.endpoint
            .as_ref()
            .map_err(|error| InvokeError::from(error.clone()))
    }
}

#[derive(Clone, Serialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub(crate) enum ResponseStreamEvent {
    Delta { content: String },
    Done,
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
    model: String,
    message: String,
    on_event: Channel<ResponseStreamEvent>,
) -> Result<(), InvokeError> {
    validate_desktop_model(&model)?;
    let endpoint = state.endpoint()?;
    send_response_stream(
        &endpoint.client,
        &endpoint.config,
        &model,
        &message,
        on_event,
    )
    .await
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
) -> Result<(), InvokeError> {
    let result = tokio::time::timeout(Duration::from_secs(120), async {
        let stream = llm::responses_stream::stream_response(client, config, model, message).await?;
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
    })
    .await
    .context("Model request timed out. Please retry later.")
    .and_then(|result| result);

    let event = match result {
        Ok(()) => ResponseStreamEvent::Done,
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
