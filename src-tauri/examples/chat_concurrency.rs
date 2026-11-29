mod common;

use tauri_agent_app_lib::{llm::semaphore, llm::stream::chat_stream_with_retry};
use tokio::task::JoinSet;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    common::init_tracing()?;
    let config = common::config_from_env()?;
    let messages = vec![
        "3句话解释一下Rust所有权机制",
        "什么是RAG，RAG对AI应用有什么好处",
        "什么是线程死锁",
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
            Ok(Err(err)) => tracing::error!("模型调用失败: {err}"),
            Err(err) => tracing::error!("任务执行失败: {err}"),
        }
    }
    Ok(())
}
