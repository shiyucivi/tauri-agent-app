//! Run with `cargo run --example responses_with_tools -- "Use calculator to compute 123 * 456."`.
//! Configure a tool-capable model in `src-tauri/.env` before running.

mod common;

use anyhow::Result;
use tauri_agent_app_lib::{
    llm::responses::response_with_tools,
    tools::{calculator::Calculator, tool::ResponsesTool},
};

#[tokio::main]
async fn main() -> Result<()> {
    common::init_tracing()?;
    let (config, model) = common::config_from_env()?;
    let client = config.create_client().map_err(anyhow::Error::msg)?;
    let message = common::message_from_args("multiply 123 by 456");
    let tools = vec![Calculator.definition()?];
    let reply = response_with_tools(&client, &config, &model, &message, tools).await?;
    tracing::info!("{reply}");
    Ok(())
}
