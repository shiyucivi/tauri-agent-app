use async_openai::types::chat::{ChatCompletionTool, ChatCompletionTools, FunctionObjectArgs};
use serde_json::json;

pub fn calculator_tool_definition() -> ChatCompletionTools {
    ChatCompletionTools::Function(ChatCompletionTool {
        function: FunctionObjectArgs::default()
            .name("calculator")
            .description("Perform basic arithemtic operations")
            .parameters(json!({
                "type": "object",
                "properties": {
                    "operator": {
                        "type": "string",
                        "description": "Arithmetic operation to perform",
                        "enum": ["add", "subtract", "multiply", "divide"]
                    },
                    "arg1": {
                        "type": "number",
                        "description": "First number for the calculation"
                    },
                    "arg2": {
                        "type": "number",
                        "description": "Second number for the calculation"
                    }
                },
                "required": ["operator", "arg1", "arg2"],
                "additionalProperties": false
            }))
            .build()
            .expect("fail to build calculator tool definition"),
    })
}
