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
        "请分两轮调用 calculator，每轮只调用一次，禁止心算。\n\
         第一轮用 add 计算 137 + 285。\n\
         等待工具成功返回后，第二轮用 multiply 将返回值乘以 19。\n\
         收到第二次成功结果后，再用中文回答。",
        &["calculator", "calculator"],
    )
    .await?;
    tracing::info!("{}", result.answer);
    Ok(())
}
