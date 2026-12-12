use std::time::Duration;

use anyhow::{Context, Result, anyhow, ensure};
use async_openai::{
    Client,
    config::OpenAIConfig,
    error::OpenAIError,
    types::responses::{CreateResponse, ImageGenToolUsage, Response, Status},
};
use serde::de::DeserializeOwned;
use serde_json::Value;

pub mod responses;
pub mod responses_stream;
pub mod responses_structured;
pub mod responses_react;
pub mod semaphore;

pub(crate) async fn create_response(
    client: &Client<OpenAIConfig>,
    request: CreateResponse,
) -> Result<Response> {
    let response = async {
        let value: Value = client.responses().create_byot(request).await?;
        deserialize(value)
    };
    match tokio::time::timeout(Duration::from_secs(120), response).await {
        Ok(Ok(response)) => Ok(response),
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
            Err(anyhow!(error).context(message))
        }
        Err(error) => {
            tracing::warn!("Model response timed out");
            Err(anyhow!(error).context("Model request timed out. Please retry later."))
        }
    }
}

pub(crate) fn ensure_completed(response: &Response) -> Result<()> {
    ensure!(
        response.error.is_none(),
        "Model request failed. Check the configuration and retry."
    );
    ensure!(
        response.status == Status::Completed,
        "The model response did not complete. Please retry."
    );
    Ok(())
}

fn extract_output_text(response: &Response) -> Result<String> {
    ensure_completed(response)?;
    response
        .output_text()
        .filter(|content| !content.trim().is_empty())
        .context("The model returned no text.")
}

fn deserialize<T: DeserializeOwned>(mut value: Value) -> Result<T, OpenAIError> {
    if let Some(response) = value.get_mut("response") {
        normalize_tool_usage(response);
    } else {
        normalize_tool_usage(&mut value);
    }
    serde_json::from_value(value)
        .map_err(|error| OpenAIError::JSONDeserialize(error, String::new()))
}

fn normalize_tool_usage(value: &mut Value) {
    let Some(usage) = value.get_mut("tool_usage") else {
        return;
    };
    let Value::Object(counts) = usage else {
        return;
    };
    // Qwen only reports tools that ran. async-openai 0.43 requires both tool counters.
    if counts.is_empty() {
        *usage = Value::Null;
    } else if counts.contains_key("web_search") && !counts.contains_key("image_gen") {
        counts.insert(
            "image_gen".into(),
            serde_json::json!(ImageGenToolUsage::default()),
        );
    }
}
