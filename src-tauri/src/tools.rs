use std::{collections::HashMap, vec};

pub mod tool;
pub mod calculator;
pub mod fs;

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