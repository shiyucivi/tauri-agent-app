use super::{ResponsesTool, ToolCall, ToolDefinition, ToolError, ToolOutput, ToolResult};
use async_openai::types::responses::Tool as OpenaiTool;
use std::{
    collections::{BTreeMap, btree_map::Entry},
    sync::Arc,
};

/// Sorted by name so every round advertises tools in the same order.
#[derive(Default)]
pub struct ToolRegistry {
    tools: BTreeMap<String, Arc<dyn ResponsesTool>>,
}

impl ToolRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn register(&mut self, tool: impl ResponsesTool + 'static) -> Result<(), ToolError> {
        match self.tools.entry(tool.definition().name) {
            Entry::Occupied(_) => Err(ToolError::Duplicate),
            Entry::Vacant(entry) => {
                entry.insert(Arc::new(tool));
                Ok(())
            }
        }
    }

    pub fn get(&self, name: &str) -> Option<&dyn ResponsesTool> {
        self.tools.get(name).map(Arc::as_ref)
    }

    pub fn definitions(&self) -> Vec<ToolDefinition> {
        self.tools.values().map(|tool| tool.definition()).collect()
    }

    pub fn display_arguments(&self, call: &ToolCall) -> Option<serde_json::Value> {
        let tool = self.get(&call.name)?;
        let arguments = serde_json::from_str(&call.arguments).ok()?;
        tool.display_arguments(&arguments)
    }

    pub fn responses_tools(&self) -> Vec<OpenaiTool> {
        self.tools
            .values()
            .map(|tool| tool.responses_tool())
            .collect()
    }

    pub async fn execute(&self, call: ToolCall) -> ToolOutput {
        let result = async {
            let tool = self.get(&call.name).ok_or(ToolError::Unknown)?;
            let args: serde_json::Value =
                serde_json::from_str(&call.arguments).map_err(|_| ToolError::InvalidArguments)?;
            // serde can also deserialize positional arrays into structs, unlike our object schemas.
            if !args.is_object() {
                return Err(ToolError::InvalidArguments);
            }
            tool.execute(args).await
        }
        .await;
        ToolOutput {
            call_id: call.call_id,
            result: result.unwrap_or_else(ToolResult::failure),
        }
    }
}
