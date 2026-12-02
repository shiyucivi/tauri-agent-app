mod common;

use anyhow::Result;
use futures::StreamExt;
use tauri_agent_app_lib::llm::stream::chat_stream;

#[tokio::main]
async fn main() -> Result<()> {
    common::init_tracing()?;
    let config = common::config_from_env()?;
    let message = common::message_from_args("Briefly explain ownership in Rust");
    let stream = chat_stream(config, &message).await?;
    futures::pin_mut!(stream);

    let result: Result<()> = async {
        while let Some(chunk) = stream.next().await {
            let text = chunk?;
            tracing::info!(target: "chat_stream", "{text}");
        }
        Ok(())
    }
    .await;
    tracing::info!(target: "chat_stream", "\n");
    result
}
