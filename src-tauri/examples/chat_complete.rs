mod common;

use anyhow::Result;
use tauri_agent_app_lib::llm::complete::chat_complete;

#[tokio::main]
async fn main() -> Result<()> {
    common::init_tracing()?;
    let config = common::config_from_env()?;
    let message = common::message_from_args("Briefly explain ownership in Rust");
    let reply = chat_complete(config, &message).await?;
    tracing::info!("{reply}");
    Ok(())
}
