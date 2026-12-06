use async_openai::error::OpenAIError;
use serde::de::DeserializeOwned;
use serde_json::Value;

pub mod responses;
pub mod responses_stream;
pub mod responses_structured;
pub mod semaphore;

fn deserialize<T: DeserializeOwned>(mut value: Value) -> Result<T, OpenAIError> {
    if let Some(response) = value.get_mut("response") {
        remove_empty_tool_usage(response);
    } else {
        remove_empty_tool_usage(&mut value);
    }
    serde_json::from_value(value)
        .map_err(|error| OpenAIError::JSONDeserialize(error, String::new()))
}

fn remove_empty_tool_usage(value: &mut Value) {
    if let Some(response) = value.as_object_mut() {
        // Qwen sends {}, but async-openai 0.43 requires image_gen and web_search here.
        if matches!(response.get("tool_usage"), Some(Value::Object(usage)) if usage.is_empty()) {
            response.remove("tool_usage");
        }
    }
}
