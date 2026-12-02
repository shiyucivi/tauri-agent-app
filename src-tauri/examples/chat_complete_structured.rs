mod common;

use anyhow::Result;
use tauri_agent_app_lib::llm::structured::chat_complete_structured;

#[tokio::main]
async fn main() -> Result<()> {
    common::init_tracing()?;
    let config = common::config_from_env()?;
    let message = common::message_from_args(
        "Create a step-by-step plan for learning Rust, including difficulty and estimated minutes.",
    );
    let plan = chat_complete_structured(config, &message).await?;
    tracing::info!("\n{}", serde_json::to_string_pretty(&plan)?);
    Ok(())
}
