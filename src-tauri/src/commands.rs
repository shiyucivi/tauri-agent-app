use std::time::Duration;

use anyhow::{Context, Result, ensure};
use async_openai::error::OpenAIError;
use futures::StreamExt;
use serde::Serialize;
use tauri::ipc::{Channel, InvokeError};

use crate::{api_config::ApiConfig, llm};

#[derive(Clone, Serialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum ChatStreamEvent {
    Delta { content: String },
    Done,
    Error { message: String },
}

#[tauri::command]
pub async fn chat_complete(config: ApiConfig, message: String) -> Result<String, InvokeError> {
    llm::complete::chat_complete(config, &message)
        .await
        .map_err(|error| InvokeError::from(error.to_string()))
}

#[tauri::command]
pub async fn chat_stream(
    config: ApiConfig,
    message: String,
    on_event: Channel<ChatStreamEvent>,
) -> Result<(), InvokeError> {
    send_chat_stream(config, message, on_event, Duration::from_secs(120)).await
}

async fn send_chat_stream(
    config: ApiConfig,
    message: String,
    on_event: Channel<ChatStreamEvent>,
    request_timeout: Duration,
) -> Result<(), InvokeError> {
    let result = tokio::time::timeout(request_timeout, async {
        let stream = llm::stream::chat_stream(config, &message).await?;
        futures::pin_mut!(stream);
        let mut has_text = false;
        while let Some(chunk) = stream.next().await {
            let content = chunk?;
            if content.is_empty() {
                continue;
            }
            has_text |= !content.trim().is_empty();
            on_event
                .send(ChatStreamEvent::Delta { content })
                .context("Failed to send the model response to the UI.")?;
        }
        ensure!(has_text, "The model returned no text.");
        Ok::<_, anyhow::Error>(())
    })
    .await
    .context("Model request timed out. Please retry later.")
    .and_then(|result| result);

    let event = match result {
        Ok(()) => ChatStreamEvent::Done,
        Err(error) => {
            let message = public_error(&error);
            tracing::warn!("{message}");
            ChatStreamEvent::Error { message }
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
