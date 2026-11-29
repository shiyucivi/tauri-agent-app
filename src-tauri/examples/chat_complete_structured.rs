mod common;

use anyhow::Result;
use tauri_agent_app_lib::llm::structured::chat_complete_structured;

#[tokio::main]
async fn main() -> Result<()> {
    common::init_tracing()?;
    let config = common::config_from_env()?;
    let message =
        common::message_from_args("为学习 Rust 制定一个分步骤计划，并给出难度和预计分钟数。");
    let plan = chat_complete_structured(config, &message).await?;
    tracing::info!("\n{}", serde_json::to_string_pretty(&plan)?);
    Ok(())
}
