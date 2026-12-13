use anyhow::{Result, ensure};
use std::sync::{Arc, Mutex};
use tauri_agent_app_lib::{
    agent::{
        AgentConfig, AgentEvent, AgentEventSink, AgentRequest, AgentResult, AgentRuntime,
        ResponsesAdapter, TracingEventSink,
    },
    tools::ToolRegistry,
};
use tokio_util::sync::CancellationToken;

#[derive(Default)]
struct ExampleEvents(Mutex<Vec<String>>);

impl AgentEventSink for ExampleEvents {
    fn emit(&self, event: AgentEvent) {
        if let AgentEvent::ToolCallFinished {
            name,
            success: true,
            ..
        } = &event
        {
            self.0.lock().unwrap().push(name.clone());
        }
        TracingEventSink.emit(event);
    }
}

/// Verify actual tool success, even if the model claims the task is complete.
pub async fn run(tools: ToolRegistry, message: &str, expected: &[&str]) -> Result<AgentResult> {
    let (config, model) = crate::common::config_from_env()?;
    let client = config.create_client().map_err(anyhow::Error::msg)?;
    let adapter = ResponsesAdapter::new(client, config);
    let runtime = AgentRuntime::new(Arc::new(adapter), tools, AgentConfig::default());
    let events = ExampleEvents::default();
    let result = runtime
        .run(
            AgentRequest {
                model,
                message: message.into(),
            },
            CancellationToken::new(),
            &events,
        )
        .await?;
    let completed = events.0.into_inner().unwrap();
    let mut calls = completed.iter();
    for &name in expected {
        ensure!(
            calls.any(|call| call == name),
            "Missing successful tool call: {name}"
        );
    }
    Ok(result)
}
