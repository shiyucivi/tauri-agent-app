use super::{ResponsesTool, Tool, ToolDefinition, ToolError, ToolResult};
use schemars::{JsonSchema, schema_for};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

#[derive(Debug, JsonSchema, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct CalculatorArgs {
    #[schemars(extend("enum" = ["add", "subtract", "multiply", "divide"]))]
    pub operator: String,
    pub arg1: f64,
    pub arg2: f64,
}

pub struct Calculator;

impl ResponsesTool for Calculator {}

#[async_trait::async_trait]
impl Tool for Calculator {
    fn definition(&self) -> ToolDefinition {
        ToolDefinition {
            name: "calculator".into(),
            description: "Perform one arithmetic operation on two numbers".into(),
            parameters: serde_json::json!(schema_for!(CalculatorArgs)),
        }
    }

    fn display_arguments(&self, arguments: &Value) -> Option<Value> {
        let operator = arguments["operator"].as_str()?;
        if !matches!(operator, "add" | "subtract" | "multiply" | "divide") {
            return None;
        }
        Some(json!({
            "operator": operator,
            "arg1": arguments["arg1"].as_number()?,
            "arg2": arguments["arg2"].as_number()?,
        }))
    }

    async fn execute(&self, arguments: Value) -> Result<ToolResult, ToolError> {
        let args: CalculatorArgs =
            serde_json::from_value(arguments).map_err(|_| ToolError::InvalidArguments)?;
        let number = calculator(&args.operator, args.arg1, args.arg2).map_err(|_| {
            match args.operator.as_str() {
                "divide" => ToolError::Execution("Cannot divide by zero"),
                _ => ToolError::InvalidArguments,
            }
        })?;
        if !number.is_finite() {
            return Err(ToolError::Execution("Non-finite result"));
        }
        Ok(ToolResult::success(serde_json::json!(number)))
    }
}

pub fn calculator(operator: &str, arg1: f64, arg2: f64) -> anyhow::Result<f64, String> {
    match operator {
        "add" => Ok(arg1 + arg2),
        "subtract" => Ok(arg1 - arg2),
        "multiply" => Ok(arg1 * arg2),
        "divide" => {
            if arg2 == 0.0 {
                Err("Cant divide by zero".into())
            } else {
                Ok(arg1 / arg2)
            }
        }
        _ => Err("Unsupported operator".into()),
    }
}
