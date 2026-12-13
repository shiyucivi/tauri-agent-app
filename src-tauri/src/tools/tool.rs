use async_openai::types::responses::{FunctionToolArgs, Tool as ResponsesDefinition};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use thiserror::Error;

#[derive(Clone, Debug)]
pub struct ToolDefinition {
    pub name: String,
    pub description: String,
    pub parameters: Value,
}

#[derive(Clone, Debug)]
pub struct ToolCall {
    pub call_id: String,
    pub name: String,
    pub arguments: String,
}

#[derive(Clone, Debug)]
pub struct ToolOutput {
    pub call_id: String,
    pub result: ToolResult,
}

/// Errors are returned to the model. Keep messages independent of raw input and OS paths.
#[derive(Debug, Error)]
pub enum ToolError {
    #[error("Tool name is already registered")]
    Duplicate,
    #[error("Unknown tool")]
    Unknown,
    #[error("Invalid arguments. Check the tool schema")]
    InvalidArguments,
    #[error("Access denied for this file")]
    AccessDenied,
    #[error("{0}")]
    Execution(&'static str),
}

#[async_trait::async_trait]
pub trait Tool: Send + Sync {
    fn definition(&self) -> ToolDefinition;
    async fn execute(&self, arguments: Value) -> Result<ToolResult, ToolError>;
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct ToolResult {
    pub success: bool,
    pub message: Option<String>,
    pub data: Value,
}

impl ToolResult {
    pub fn success(data: Value) -> Self {
        Self {
            success: true,
            message: None,
            data,
        }
    }

    pub fn failure(error: ToolError) -> Self {
        Self {
            success: false,
            message: Some(error.to_string()),
            data: Value::Null,
        }
    }
}

#[async_trait::async_trait]
pub trait ResponsesTool: Send + Sync {
    fn name(&self) -> &str;
    fn description(&self) -> &str;
    fn parameters(&self) -> Value;
    async fn execute(&self, args_json: &str) -> anyhow::Result<ToolResult>;
    fn definition(&self) -> anyhow::Result<ResponsesDefinition> {
        let function = ResponsesDefinition::Function(
            FunctionToolArgs::default()
                .name(self.name())
                .description(self.description())
                .parameters(self.parameters())
                .build()
                .map_err(|e| {
                    anyhow::anyhow!("Failed to build tool definition for {}, {}", self.name(), e)
                })?,
        );
        Ok(function)
    }
}
