mod common;

use tauri_agent_app_lib::{llm::semaphore, llm::stream::chat_stream_with_retry};
use tokio::task::JoinSet;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    common::init_tracing()?;
    let config = common::config_from_env()?;
    let messages = vec![
        "Explain Rust ownership in three sentences",
        "Explain RAG and its benefits for AI applications",
        "Explain thread deadlocks",
    ];
    let mut set = JoinSet::new();
    for message in messages {
        let config = config.clone();
        let message = message.to_string();
        set.spawn(async move {
            let permit = semaphore::get_semaphore().acquire().await?;
            let output = chat_stream_with_retry(config, &message).await?;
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
