use std::time::Duration;

use anyhow::{Context, Result, anyhow, ensure};
use async_openai::{
    Client,
    error::OpenAIError,
    types::chat::{CreateChatCompletionRequestArgs, ResponseFormat, ResponseFormatJsonSchema},
};

use crate::{api_config::ApiConfig, models::action_plan::ActionPlan};

pub async fn chat_complete_structured(config: ApiConfig, message: &str) -> Result<ActionPlan> {
    let text = message.trim();
    ensure!(!text.is_empty(), "Message must not be empty.");
    let client = Client::with_config(config.to_openai_config().map_err(anyhow::Error::msg)?);

    let schema = schemars::schema_for!(ActionPlan);
    let schema_json = schema.as_value().clone();
    let format_setting = ResponseFormat::JsonSchema {
        json_schema: ResponseFormatJsonSchema {
            description: Some(
                "A step-by-step agent action plan with difficulty and time estimate".into(),
            ),
            name: "action_plan".into(),
            schema: schema_json,
            strict: Some(true),
        },
    };

    let request = CreateChatCompletionRequestArgs::default()
        .model(config.model.trim())
        .messages(config.chat_messages(text))
        .response_format(format_setting)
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
    let plan = serde_json::from_str(&content)
        .context("Failed to parse the action plan returned by the model.")?;
    tracing::info!("Single-turn completion finished");
    Ok(plan)
}
