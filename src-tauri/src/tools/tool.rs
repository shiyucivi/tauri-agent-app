use serde::{Deserialize, Serialize};
use serde_json::Value;
use async_openai::types::responses::{Tool, FunctionToolArgs};

#[derive(Deserialize, Serialize)]
pub struct ToolResult {
    pub success: bool,
    pub message: Option<String>,
    pub data: Value
}

#[async_trait::async_trait]
pub trait ResponsesTool: Send + Sync {
    fn name(&self) -> &str;
    fn description(&self) -> &str;
    fn parameters(&self) -> Value;
    async fn execute(&self, args_json: &str) -> anyhow::Result<ToolResult>;
    fn definition(&self) -> anyhow::Result<Tool> {
        let function = Tool::Function(
            FunctionToolArgs::default()
                .name(self.name())
                .description(self.description())
                .parameters(self.parameters())
                .build()
                .map_err(|e| {
                    anyhow::anyhow!("Failed to build tool definition for {}, {}", self.name(), e)
                })?
        );
        Ok(function)
    }
}