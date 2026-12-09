use async_openai::{error::OpenAIError, types::responses::ImageGenToolUsage};
use serde::de::DeserializeOwned;
use serde_json::Value;

pub mod responses;
pub mod responses_stream;
pub mod responses_structured;
pub mod responses_react;
pub mod semaphore;

fn deserialize<T: DeserializeOwned>(mut value: Value) -> Result<T, OpenAIError> {
    if let Some(response) = value.get_mut("response") {
        normalize_tool_usage(response);
    } else {
        normalize_tool_usage(&mut value);
    }
    serde_json::from_value(value)
        .map_err(|error| OpenAIError::JSONDeserialize(error, String::new()))
}

fn normalize_tool_usage(value: &mut Value) {
    let Some(usage) = value.get_mut("tool_usage") else {
        return;
    };
    let Value::Object(counts) = usage else {
        return;
    };
    // Qwen only reports tools that ran. async-openai 0.43 requires both tool counters.
    if counts.is_empty() {
        *usage = Value::Null;
    } else if counts.contains_key("web_search") && !counts.contains_key("image_gen") {
        counts.insert(
            "image_gen".into(),
            serde_json::json!(ImageGenToolUsage::default()),
        );
    }
}
