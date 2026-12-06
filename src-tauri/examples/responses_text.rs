mod common;

use anyhow::Result;
use tauri_agent_app_lib::llm::responses::response_text;

#[tokio::main]
async fn main() -> Result<()> {
    common::init_tracing()?;
    let (config, model) = common::config_from_env()?;
    let client = config.create_client().map_err(anyhow::Error::msg)?;
    let message = common::message_from_args("Briefly explain ownership in Rust");
    let reply = response_text(&client, &config, &model, &message).await?;
    tracing::info!("{reply}");
    Ok(())
}
