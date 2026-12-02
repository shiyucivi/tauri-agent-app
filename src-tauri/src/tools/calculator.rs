pub mod definition;
use serde::Deserialize;

#[derive(Deserialize)]
pub struct CalculatorArgs {
    pub operator: String,
    pub arg1: f64,
    pub arg2: f64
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