//! Run with `cargo run --example chat_complete_with_tools -- "Use calculator to compute 123 * 456."`.
//! Configure a tool-capable model in `src-tauri/.env` before running.

mod common;

use anyhow::Result;
use tauri_agent_app_lib::{llm::complete::chat_complete_with_tools, tools::builtin_tools};

#[tokio::main]
async fn main() -> Result<()> {
    common::init_tracing()?;
    let config = common::config_from_env()?;
    let message = common::message_from_args(
        "multiply 123 by 456",
    );
    let reply = chat_complete_with_tools(config, &message, builtin_tools()).await?;
    tracing::info!("{reply}");
    Ok(())
}
