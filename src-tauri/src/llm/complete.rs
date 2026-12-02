use std::time::Duration;

use anyhow::{Context, Result, anyhow, ensure};
use async_openai::{
    Client, error::OpenAIError, types::chat::{ChatCompletionMessageToolCalls, ChatCompletionRequestAssistantMessageArgs, ChatCompletionRequestToolMessageArgs, ChatCompletionTools, CreateChatCompletionRequestArgs}
};

use crate::api_config::ApiConfig;
use crate::tools::calculator::{CalculatorArgs, calculator};

pub async fn chat_complete(config: ApiConfig, message: &str) -> Result<String> {
    let text = message.trim();
    ensure!(!text.is_empty(), "Message must not be empty.");
    let client = Client::with_config(config.to_openai_config().map_err(anyhow::Error::msg)?);

    let request = CreateChatCompletionRequestArgs::default()
        .model(config.model.trim())
        .messages(config.chat_messages(text))
        .stream(false)
        .build()
        .context("Failed to build the model request.")?;

    tracing::info!("Starting single-turn completion");
    let chat = client.chat();
    let response = match tokio::time::timeout(Duration::from_secs(120), chat.create(request)).await
    {
        Ok(Ok(response)) => response,
        Ok(Err(error)) => {
            let message = match &error {
                OpenAIError::ApiError(error) => format!(
                    "Model API error (HTTP {}). Check model settings, quota, or service status.",
                    error.status_code.as_u16()
                ),
                OpenAIError::JSONDeserialize(..) => {
                    "Model API response format is not OpenAI-compatible.".into()
                }
                OpenAIError::Reqwest(_) => {
                    "Cannot connect to the model API. Check the URL and network.".into()
                }
                _ => "Model request failed. Check the configuration and retry.".into(),
            };
            tracing::warn!("{message}");
            return Err(anyhow!(error).context(message));
        }
        Err(error) => {
            tracing::warn!("Single-turn completion timed out");
            return Err(anyhow!(error).context("Model request timed out. Please retry later."));
        }
    };
    let content = response
        .choices
        .into_iter()
        .next()
        .and_then(|choice| choice.message.content)
        .filter(|content| !content.trim().is_empty())
        .with_context(|| {
            tracing::warn!("Model returned no text");
            "The model returned no text."
        })?;
    tracing::info!("Single-turn completion finished");
    Ok(content)
}

pub async fn chat_complete_with_tools(config: ApiConfig, message: &str, tools: Vec<ChatCompletionTools>) -> Result<String> {
    let text = message.trim();
    ensure!(!text.is_empty(), "Message must not be empty.");
    let client = Client::with_config(config.to_openai_config().map_err(anyhow::Error::msg)?);

    let mut messages = config.chat_messages(text); 
    let request = CreateChatCompletionRequestArgs::default()
        .model(config.model.trim())
        .messages(messages.clone())
        .stream(false)
        .tools(tools)
        .build()
        .context("Failed to build the model request.")?;

    tracing::info!("Starting single-turn completion");
    let chat = client.chat();
    let response = match tokio::time::timeout(Duration::from_secs(120), chat.create(request)).await
    {
        Ok(Ok(response)) => response,
        Ok(Err(error)) => {
            let message = match &error {
                OpenAIError::ApiError(error) => format!(
                    "Model API error (HTTP {}). Check model settings, quota, or service status.",
                    error.status_code.as_u16()
                ),
                OpenAIError::JSONDeserialize(..) => {
                    "Model API response format is not OpenAI-compatible.".into()
                }
                OpenAIError::Reqwest(_) => {
                    "Cannot connect to the model API. Check the URL and network.".into()
                }
                _ => "Model request failed. Check the configuration and retry.".into(),
            };
            tracing::warn!("{message}");
            return Err(anyhow!(error).context(message));
        }
        Err(error) => {
            tracing::warn!("Single-turn completion timed out");
            return Err(anyhow!(error).context("Model request timed out. Please retry later."));
        }
    };
    let message = response
        .choices
        .into_iter()
        .next()
        .ok_or_else(|| anyhow!("No choice in response"))?
        .message;
    if let Some(tool_calls) = message.tool_calls {
        messages.push(
            ChatCompletionRequestAssistantMessageArgs::default()
                .tool_calls(tool_calls.clone())
                .build()?
                .into()
        );
        for tool_call in tool_calls {
            match tool_call {
                ChatCompletionMessageToolCalls::Function(function_call) => {
                    let function_name = function_call.function.name;
                    let arguments = function_call.function.arguments;
                    if function_name == "calculator" {
                        let args: CalculatorArgs = serde_json::from_str(&arguments)?;
                        let cal_res = match calculator(&args.operator, args.arg1, args.arg2) {
                            Ok(num) => num.to_string(),
                            Err(err) => err
                        };
                        messages.push(
                            ChatCompletionRequestToolMessageArgs::default()
                                .tool_call_id(function_call.id.clone())
                                .content(cal_res)
                                .build()?
                                .into()
                        )
                    }
                },
                _ => {
                    tracing::error!("Unsupported tool");
                }
            }
        }
        let request = CreateChatCompletionRequestArgs::default()
            .model(config.model.trim())
            .messages(messages.clone())
            .stream(false)
            .build()
            .context("Failed to build the model request.")?;
        let response = client.chat().create(request).await?;
        let content = response
            .choices
            .into_iter()
            .next()
            .and_then(|choice| choice.message.content)
            .filter(|content| !content.trim().is_empty())
            .ok_or_else(|| anyhow!("No choice in response"))?;
        return Ok(content.to_string());
    }
    
    let content = message.content.ok_or_else(|| {
        anyhow!("No content in response")
    });
    tracing::info!("Single-turn completion finished");
    content
}
