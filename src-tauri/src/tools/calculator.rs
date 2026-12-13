use super::tool::{ResponsesTool, Tool, ToolDefinition, ToolError, ToolResult};
use schemars::{JsonSchema, schema_for};
use serde::{Deserialize, Serialize};

#[derive(Debug, JsonSchema, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct CalculatorArgs {
    #[schemars(extend("enum" = ["add", "subtract", "multiply", "divide"]))]
    pub operator: String,
    pub arg1: f64,
    pub arg2: f64,
}

pub struct Calculator;

#[async_trait::async_trait]
impl Tool for Calculator {
    fn definition(&self) -> ToolDefinition {
        ToolDefinition {
            name: "calculator".into(),
            description: "Perform one arithmetic operation on two numbers".into(),
            parameters: serde_json::json!(schema_for!(CalculatorArgs)),
        }
    }

    async fn execute(&self, arguments: serde_json::Value) -> Result<ToolResult, ToolError> {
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

#[async_trait::async_trait]
impl ResponsesTool for Calculator {
    fn name(&self) -> &str {
        "calculator"
    }
    fn description(&self) -> &str {
        "Perform basic arithmetic operations"
    }
    fn parameters(&self) -> serde_json::Value {
        serde_json::to_value(schema_for!(CalculatorArgs))
            .expect("Failed to serialize CalculatorArgs schema")
    }
    async fn execute(&self, args_json: &str) -> anyhow::Result<ToolResult> {
        let args: CalculatorArgs = serde_json::from_str(args_json)?;
        let operator = args.operator;
        let arg1 = args.arg1;
        let arg2 = args.arg2;
        let result = calculator(&operator, arg1, arg2).map_err(|e| anyhow::anyhow!(e))?;
        Ok(ToolResult {
            success: true,
            message: None,
            data: serde_json::json!(result),
        })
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
