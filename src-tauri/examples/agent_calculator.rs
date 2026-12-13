mod common;
#[path = "common/agent.rs"]
mod example;

use anyhow::Result;
use tauri_agent_app_lib::tools::{ToolRegistry, calculator::Calculator};

#[tokio::main]
async fn main() -> Result<()> {
    common::init_tracing()?;
    let mut tools = ToolRegistry::new();
    tools.register(Calculator)?;
    let result = example::run(
        tools,
        "请计算 (137 + 285) × 19。先调用 calculator 求和，再将返回的结果用于第二次 calculator 乘法调用，最后用中文回答。",
        &["calculator", "calculator"],
    ).await?;
    tracing::info!("{}", result.answer);
    Ok(())
}
