use std::{collections::HashMap, vec};

use crate::tools::calculator::definition::calculator_tool_definition;
use async_openai::types::responses::Tool;

pub mod tool;
pub mod calculator;
pub mod fs;

pub fn builtin_tools() -> Vec<Tool> {
    vec![calculator_tool_definition()]
}

pub type ToolBox = HashMap<String, Box<dyn tool::ResponsesTool>>;

pub fn bulitin_tools_registry() -> ToolBox {
    let tools: Vec<Box<dyn tool::ResponsesTool>> = vec![
        Box::new(calculator::Calculator),
        Box::new(fs::TextReaderTool),
        Box::new(fs::TextWriterTool)
    ];
    tools.into_iter()
        .map(|t| (t.name().to_string(), t))
        .collect()
}