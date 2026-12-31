use thiserror::Error;

/// Public, log-safe failure categories. Tool failures are returned to the model separately.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Error, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum AgentError {
    #[error("Model and message must not be empty")]
    InvalidRequest,
    #[error("Current task exceeds the input token budget")]
    ContextExceeded,
    #[error("Failed to build the model request")]
    RequestBuild,
    #[error("Model request failed")]
    ModelRequest,
    #[error("The model stream ended before the response completed")]
    StreamInterrupted,
    #[error("The model response did not complete")]
    Incomplete,
    #[error("The model declined to answer")]
    Refused,
    #[error("Invalid model response or tool call sequence")]
    Protocol,
    #[error("The model returned no answer")]
    EmptyAnswer,
    #[error("Model round limit exceeded")]
    MaxRoundsExceeded,
    #[error("Tool call limit exceeded")]
    MaxToolCallsExceeded,
    #[error("Agent run cancelled")]
    Cancelled,
}
