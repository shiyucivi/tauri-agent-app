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
                .context("无法向界面发送模型回复。")?;
        }
        ensure!(has_text, "模型未返回文字内容。");
        Ok::<_, anyhow::Error>(())
    })
    .await
    .context("模型请求超时，请稍后重试。")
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
        .map_err(|_| InvokeError::from("无法向界面发送模型回复。"))
}

fn public_error(error: &anyhow::Error) -> String {
    match error.downcast_ref::<OpenAIError>() {
        Some(OpenAIError::ApiError(error)) => format!(
            "模型 API 返回错误（HTTP {}），请检查模型配置、额度或服务状态。",
            error.status_code.as_u16()
        ),
        Some(OpenAIError::JSONDeserialize(..)) => "模型 API 响应格式不符合 OpenAI 标准。".into(),
        Some(OpenAIError::Reqwest(_)) => "无法连接模型 API，请检查地址和网络。".into(),
        Some(OpenAIError::StreamError(_)) => "模型响应流中断，请检查网络后重试。".into(),
        Some(_) => "模型调用失败，请检查配置后重试。".into(),
        None => error.to_string(),
    }
}
