use anyhow::{Context, Result,  ensure};
use async_openai::{
    Client,
    types::chat::{ChatCompletionRequestUserMessage, CreateChatCompletionRequestArgs},
};
use futures::{Stream, StreamExt};

use crate::api_config::ApiConfig;

pub async fn chat_stream(
    config: ApiConfig,
    message: String,
) -> Result<impl Stream<Item = Result<String>>> {
    let text = message.trim();
    ensure!(!text.is_empty(), "消息不能为空。");
    let client = Client::with_config(config.to_openai_config().map_err(anyhow::Error::msg)?);

    let request = CreateChatCompletionRequestArgs::default()
        .model(config.model.trim())
        .messages([ChatCompletionRequestUserMessage::from(text).into()])
        .stream(true)
        .build()
        .context("无法构造模型请求。")?;

    tracing::info!("Starting stream completion");
    let mut stream = client.chat().create_stream(request).await?;
    
    Ok(async_stream::stream! {
        while let Some(response) = stream.next().await {
            match response {
                Ok(chunk) => {
                    if let Some(choice) = chunk.choices.first() {
                        if let Some(new_text) = &choice.delta.content {
                            yield Ok(new_text.clone());
                        }
                    }
                }
                Err(err) => yield Err(err.into()),
            }
        }
    })
    // tracing::info!("Completion finished");
    // Ok(content)
}
