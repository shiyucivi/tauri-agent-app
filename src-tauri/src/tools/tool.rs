use async_openai::types::responses::{FunctionTool, Tool as OpenaiTool};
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

    /// Opt in only the fields safe to show in the conversation.
    fn display_arguments(&self, _arguments: &Value) -> Option<Value> {
        None
    }

    async fn execute(&self, arguments: Value) -> Result<ToolResult, ToolError>;
}

/// Opt in to the Responses API using the tool's existing name, description and schema.
pub trait ResponsesTool: Tool {
    fn responses_tool(&self) -> OpenaiTool {
        let definition = self.definition();
        OpenaiTool::Function(FunctionTool {
            name: definition.name,
            description: Some(definition.description),
            parameters: Some(definition.parameters),
            ..Default::default()
        })
    }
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
