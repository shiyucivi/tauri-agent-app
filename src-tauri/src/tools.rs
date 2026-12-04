use crate::tools::calculator::definition::calculator_tool_definition;
use async_openai::types::responses::Tool;
pub mod calculator;

pub fn builtin_tools() -> Vec<Tool> {
    vec![calculator_tool_definition()]
}
