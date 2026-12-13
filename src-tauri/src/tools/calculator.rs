use serde::{Deserialize, Serialize};
use schemars::{JsonSchema, schema_for};
use super::tool::{ToolResult, ResponsesTool};

#[derive(Debug, JsonSchema, Deserialize, Serialize)]
#[schemars(deny_unknown_fields)]
pub struct CalculatorArgs {
    #[schemars(extend("enum" = ["add", "subtract", "multiply", "divide"]))]
    pub operator: String,
    pub arg1: f64,
    pub arg2: f64
}

pub struct Calculator;

#[async_trait::async_trait]
impl ResponsesTool for Calculator {
    fn name(&self) -> &str {
        "calculator"
    }
    fn description(&self) ->  &str {
        "Perform basic arithemtic operations"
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
        let result = calculator(&operator, arg1, arg2).map_err( |e| anyhow::anyhow!(e))?;
        Ok(ToolResult {
            success: true,
            message: None,
            data: serde_json::json!(result)
        })
    }
}

pub fn calculator(operator: &str, arg1: f64, arg2: f64) -> anyhow::Result<f64, String> {
    match operator {
        "add" => {
            Ok(arg1 + arg2)
        },
        "subtract" => {
            Ok(arg1 - arg2)
        },
        "multiply" => {
            Ok(arg1 * arg2)
        },
        "divide" => {
            if arg2 == 0.0 {
                Err(format!("Cant divide by zero"))
            } else {
                Ok(arg1 / arg2)
            }
        },
        _ => Err(format!("Unsupported operator"))
    }
}
