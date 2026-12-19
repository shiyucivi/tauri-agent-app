//! Run with `cargo run --manifest-path src-tauri/Cargo.toml --example agent_stream`.
mod common;

use anyhow::Result;
use std::sync::Arc;
use tauri_agent_app_lib::{
    agent::{
        AgentConfig, AgentEvent, AgentEventSink, AgentRequest, AgentRuntime, ResponsesAdapter,
        TracingEventSink,
    },
    tools::{ToolRegistry, calculator::Calculator},
};
use tokio_util::sync::CancellationToken;

struct ConsoleEvents;

impl AgentEventSink for ConsoleEvents {
    fn emit(&self, event: AgentEvent) {
        match event {
            AgentEvent::TextDelta { content, .. } => {
                // The example formatter flushes these fragments without prefixes or newlines.
                tracing::info!(target: "responses_stream", "{content}");
                return;
            }
            AgentEvent::RoundCompleted { .. }
            | AgentEvent::RunFailed { .. }
            | AgentEvent::RunCancelled { .. } => {
                tracing::info!(target: "responses_stream", "\n");
            }
            _ => {}
        }
        TracingEventSink.emit(event);
    }
}

#[tokio::main]
async fn main() -> Result<()> {
    common::init_tracing()?;
    let (config, model) = common::config_from_env()?;
    let client = config.create_client().map_err(anyhow::Error::msg)?;
    let mut tools = ToolRegistry::new();
    tools.register(Calculator)?;
    let runtime = AgentRuntime::new(
        Arc::new(ResponsesAdapter::new(client, config)),
        tools,
        AgentConfig::default(),
    );
    let message = common::message_from_args(
        "请先说明计算步骤，再分两轮调用 calculator 计算 (137 + 285) × 19，最后用中文解释结果。",
    );
    runtime
        .run(
            AgentRequest { model, message },
            CancellationToken::new(),
            &ConsoleEvents,
        )
        .await?;
    // The final answer has already been displayed through TextDelta.
    Ok(())
}
