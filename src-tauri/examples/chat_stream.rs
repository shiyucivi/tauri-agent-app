mod common;

use std::io::{self, Write};

use anyhow::Result;
use futures::StreamExt;
use tauri_agent_app_lib::llm::stream::chat_stream;

#[tokio::main]
async fn main() -> Result<()> {
    let config = common::config_from_env()?;
    let message = common::message_from_args("请用中文简单介绍一下 Rust 的所有权。");
    let stream = chat_stream(config, message).await?;
    futures::pin_mut!(stream);

    let mut output = io::stdout();
    while let Some(chunk) = stream.next().await {
        write!(output, "{}", chunk?)?;
        output.flush()?;
    }
    writeln!(output)?;
    Ok(())
}
