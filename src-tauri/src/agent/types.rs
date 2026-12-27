use crate::context::{SummaryUsage, TokenUsage};
use std::time::Duration;
use uuid::Uuid;

pub struct AgentRequest {
    pub model: String,
    pub message: String,
}

#[derive(Clone, Debug)]
pub struct AgentConfig {
    pub max_rounds: usize,
    pub max_tool_calls: usize,
}

impl Default for AgentConfig {
    fn default() -> Self {
        Self {
            max_rounds: 8,
            max_tool_calls: 16,
        }
    }
}

#[derive(Debug)]
pub struct AgentResult {
    pub run_id: Uuid,
    pub answer: String,
    pub rounds: usize,
    pub tool_calls: usize,
    pub elapsed: Duration,
    /// Sum of rounds with provider telemetry, absent if none reported it.
    pub usage: Option<TokenUsage>,
    pub reported_rounds: usize,
    /// Auxiliary summarization calls, separate from the main model rounds.
    pub summary_usage: SummaryUsage,
}
