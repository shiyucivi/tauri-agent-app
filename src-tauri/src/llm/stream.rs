use crate::api_config::ApiConfig;
use anyhow::{Context, Result, ensure};
use async_openai::{Client, types::chat::CreateChatCompletionRequestArgs};
use backon::{ExponentialBuilder, Retryable};
use futures::{Stream, StreamExt};

pub async fn chat_stream(
    config: ApiConfig,
    message: &str,
) -> Result<impl Stream<Item = Result<String>>> {
    let text = message.trim();
    ensure!(!text.is_empty(), "Message must not be empty.");
    let client = Client::with_config(config.to_openai_config().map_err(anyhow::Error::msg)?);

    let request = CreateChatCompletionRequestArgs::default()
        .model(config.model.trim())
        .messages(config.chat_messages(text))
        .stream(true)
        .build()
        .context("Failed to build the model request.")?;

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

pub async fn chat_stream_with_retry(config: ApiConfig, message: &str) -> Result<String> {
    let op = || async {
        let config = config.clone();
        let s = chat_stream(config, message).await?;
        futures::pin_mut!(s);
        let mut output = String::new();
        while let Some(result) = s.next().await {
            match result {
                Ok(txt) => {
                    output.push_str(&txt);
                }
                Err(err) => {
                    tracing::error!("\nError while streaming: {}", err);
                    return Err(err);
                }
            }
        }
        Ok(output)
    };
    op.retry(ExponentialBuilder::default().with_max_times(3))
        .await
}
