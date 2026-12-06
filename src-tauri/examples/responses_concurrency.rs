mod common;

use std::sync::Arc;

use tauri_agent_app_lib::llm::{responses_stream::stream_response_with_retry, semaphore};
use tokio::task::JoinSet;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    common::init_tracing()?;
    let (config, model) = common::config_from_env()?;
    let client = Arc::new(config.create_client().map_err(anyhow::Error::msg)?);
    let config = Arc::new(config);
    let model: Arc<str> = model.into();
    let messages = vec![
        "Explain Rust ownership in three sentences",
        "Explain RAG and its benefits for AI applications",
        "Explain thread deadlocks",
    ];
    let mut set = JoinSet::new();
    for message in messages {
        let client = Arc::clone(&client);
        let config = Arc::clone(&config);
        let model = Arc::clone(&model);
        let message = message.to_string();
        set.spawn(async move {
            let permit = semaphore::get_semaphore().acquire().await?;
            let output = stream_response_with_retry(&client, &config, &model, &message).await?;
            drop(permit);
            Ok::<(String, String), anyhow::Error>((message.to_owned(), output))
        });
    }
    while let Some(res) = set.join_next().await {
        match res {
            Ok(Ok((message, result))) => tracing::info!("{message}\n{result}"),
            Ok(Err(err)) => tracing::error!("Model request failed: {err}"),
            Err(err) => tracing::error!("Task failed: {err}"),
        }
    }
    Ok(())
}
