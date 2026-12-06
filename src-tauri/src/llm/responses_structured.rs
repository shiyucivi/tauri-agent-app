use anyhow::{Context, Result, ensure};
use async_openai::{Client, config::OpenAIConfig, types::responses::ResponseFormatJsonSchema};

use super::responses::{create_response, extract_output_text};
use crate::{api_config::ApiConfig, models::action_plan::ActionPlan};

pub async fn response_structured(
    client: &Client<OpenAIConfig>,
    config: &ApiConfig,
    model: &str,
    message: &str,
) -> Result<ActionPlan> {
    let text = message.trim();
    ensure!(!text.is_empty(), "Message must not be empty.");
    let schema = schemars::schema_for!(ActionPlan);
    let request = config
        .response_request(model, text)?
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
    let response = create_response(client, request).await?;
    let content = extract_output_text(&response)?;
    let plan = serde_json::from_str(&content)
        .context("Failed to parse the action plan returned by the model.")?;
    tracing::info!("Structured response finished");
    Ok(plan)
}
