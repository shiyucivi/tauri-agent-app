use anyhow::{Context, Result, ensure};
use async_openai::{Client, types::responses::ResponseFormatJsonSchema};

use super::complete::{create_response, response_text};
use crate::{api_config::ApiConfig, models::action_plan::ActionPlan};

pub async fn chat_complete_structured(config: ApiConfig, message: &str) -> Result<ActionPlan> {
    let text = message.trim();
    ensure!(!text.is_empty(), "Message must not be empty.");
    let client = Client::with_config(config.to_openai_config().map_err(anyhow::Error::msg)?);
    let schema = schemars::schema_for!(ActionPlan);
    let request = config
        .response_request(text)
        .text(ResponseFormatJsonSchema {
            description: Some(
                "A step-by-step agent action plan with difficulty and time estimate".into(),
            ),
            name: "action_plan".into(),
            schema: schema.as_value().clone(),
            strict: Some(true),
        })
        .stream(false)
        .build()
        .context("Failed to build the model request.")?;

    tracing::info!("Starting structured response");
    let response = create_response(&client, request).await?;
    let content = response_text(&response)?;
    let plan = serde_json::from_str(&content)
        .context("Failed to parse the action plan returned by the model.")?;
    tracing::info!("Structured response finished");
    Ok(plan)
}
