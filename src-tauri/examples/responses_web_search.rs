mod common;

use std::todo;

use anyhow::{Context, Result};
use async_openai::types::responses::{OutputItem, WebSearchToolCallAction};
use tauri_agent_app_lib::llm::responses::response_with_web_search;

#[tokio::main]
async fn main() -> Result<()> {
    common::init_tracing()?;
    let (config, model) = common::config_from_env()?;
    let client = config.create_client().map_err(anyhow::Error::msg)?;
    let message = common::message_from_args(
        "曼联最近五场比赛的战绩",
    );
    let response = response_with_web_search(&client, &config, &model, &message).await?;
    let reply = response
        .output_text()
        .filter(|text| !text.trim().is_empty())
        .context("The model returned no text.")?;
    tracing::info!("{reply}");

    for item in &response.output {
        if let OutputItem::WebSearchCall(call) = item
            && let Some(WebSearchToolCallAction::Search(action)) = &call.action
        {
            for source in action.sources.iter().flatten() {
                tracing::info!("搜索来源 {}", source.url);
            }
        }
    }
    Ok(())
}
