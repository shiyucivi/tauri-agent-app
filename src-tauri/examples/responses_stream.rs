mod common;

use anyhow::Result;
use futures::StreamExt;
use tauri_agent_app_lib::llm::responses_stream::response_stream;
use tokio_util::sync::CancellationToken;

#[tokio::main]
async fn main() -> Result<()> {
    common::init_tracing()?;
    let (config, model) = common::config_from_env()?;
    let client = config.create_client().map_err(anyhow::Error::msg)?;
    let message = common::message_from_args("Briefly explain ownership in Rust");
    let stream =
        response_stream(&client, &config, &model, &message, CancellationToken::new()).await?;
    futures::pin_mut!(stream);

    let result: Result<()> = async {
        while let Some(chunk) = stream.next().await {
            let text = chunk?;
            tracing::info!(target: "responses_stream", "{text}");
        }
        Ok(())
    }
    .await;
    tracing::info!(target: "responses_stream", "\n");
    result
}
