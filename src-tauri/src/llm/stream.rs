use crate::api_config::ApiConfig;
use anyhow::{Context, Result, anyhow, ensure};
use async_openai::{Client, types::responses::ResponseStreamEvent};
use backon::{ExponentialBuilder, Retryable};
use futures::{Stream, StreamExt};

pub async fn chat_stream(
    config: ApiConfig,
    message: &str,
) -> Result<impl Stream<Item = Result<String>>> {
    let text = message.trim();
    ensure!(!text.is_empty(), "Message must not be empty.");
    let client = Client::with_config(config.to_openai_config().map_err(anyhow::Error::msg)?);

    let request = config
        .response_request(text)
        .stream(true)
        .build()
        .context("Failed to build the model request.")?;

    tracing::info!("Starting stream completion");
    let mut stream = client
        .responses()
        .create_stream_byot::<_, serde_json::Value>(request)
        .await?;

    Ok(async_stream::stream! {
        while let Some(event) = stream.next().await {
            match event.and_then(super::response::deserialize::<ResponseStreamEvent>) {
                Ok(ResponseStreamEvent::ResponseOutputTextDelta(event)) => yield Ok(event.delta),
                Ok(ResponseStreamEvent::ResponseCompleted(event)) => {
                    if let Err(error) = super::complete::ensure_completed(&event.response) {
                        yield Err(error);
                    }
                    return;
                }
                Ok(ResponseStreamEvent::ResponseFailed(_))
                | Ok(ResponseStreamEvent::ResponseError(_)) => {
                    yield Err(anyhow!("Model request failed. Check the configuration and retry."));
                    return;
                }
                Ok(ResponseStreamEvent::ResponseIncomplete(_)) => {
                    yield Err(anyhow!("The model response did not complete. Please retry."));
                    return;
                }
                Ok(ResponseStreamEvent::ResponseRefusalDelta(_))
                | Ok(ResponseStreamEvent::ResponseRefusalDone(_)) => {
                    yield Err(anyhow!("The model declined to answer."));
                    return;
                }
                Ok(_) => {}
                Err(error) => {
                    yield Err(error.into());
                    return;
                }
            }
        }
        yield Err(anyhow!("Model response stream ended before completion. Please retry."));
    })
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
