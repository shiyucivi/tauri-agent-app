mod common;

use anyhow::Result;
use tauri_agent_app_lib::llm::responses_structured::response_structured;

#[tokio::main]
async fn main() -> Result<()> {
    common::init_tracing()?;
    let (config, model) = common::config_from_env()?;
    let client = config.create_client().map_err(anyhow::Error::msg)?;
    let message = common::message_from_args(
        "Create a step-by-step plan for learning Rust, including difficulty and estimated minutes.",
    );
    let plan = response_structured(&client, &config, &model, &message).await?;
    tracing::info!("\n{}", serde_json::to_string_pretty(&plan)?);
    Ok(())
}
