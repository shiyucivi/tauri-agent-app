use std::{collections::HashMap, vec};

pub mod calculator;
pub mod filesystem;
pub mod fs;
pub mod registry;
pub mod tool;

pub use registry::ToolRegistry;
pub use tool::{Tool, ToolCall, ToolDefinition, ToolError, ToolOutput, ToolResult};

pub type ToolBox = HashMap<String, Box<dyn tool::ResponsesTool>>;

/// Legacy example tools, including unrestricted filesystem access.
/// AgentRuntime only uses the tools explicitly registered in ToolRegistry.
pub fn bulitin_tools_registry() -> ToolBox {
    let tools: Vec<Box<dyn tool::ResponsesTool>> = vec![
        Box::new(calculator::Calculator),
        Box::new(fs::TextReaderTool),
        Box::new(fs::TextWriterTool),
    ];
    tools
        .into_iter()
        .map(|t| (t.name().to_string(), t))
        .collect()
}
