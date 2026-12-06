mod common;

use anyhow::Result;
use async_openai::types::responses::{EasyInputMessage, InputItem, Role};
use tauri_agent_app_lib::llm::complete::chat;

#[tokio::main]
async fn main() -> Result<()> {
    common::init_tracing()?;
    let config = common::config_from_env()?;
    let mut messages: Vec<InputItem> = vec![
        EasyInputMessage {
            role: Role::User,
            content: common::message_from_args("我叫小明，请记住我的名字。").into(),
            ..Default::default()
        }
        .into(),
    ];
    let response = chat(config.clone(), messages.clone()).await?;
    tracing::info!("{}", response.output_text().unwrap_or_default());
    messages.extend(response.output.into_iter().map(InputItem::from));
    messages.push(
        EasyInputMessage {
            role: Role::User,
            content: "我叫什么名字？".into(),
            ..Default::default()
        }
        .into(),
    );
    let response = chat(config, messages).await?;
    tracing::info!("{}", response.output_text().unwrap_or_default());
    Ok(())
}
