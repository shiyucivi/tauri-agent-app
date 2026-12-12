use std::fmt;

use crate::api_config::ApiConfig;
use anyhow::{Context, Result, anyhow, ensure};
use async_openai::{Client, config::OpenAIConfig, types::responses::ResponseStreamEvent};
use backon::{ExponentialBuilder, Retryable};
use futures::{Stream, StreamExt};
use tokio_util::sync::CancellationToken;

#[derive(Debug)]
pub struct ResponseStreamCancelled;

impl fmt::Display for ResponseStreamCancelled {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("Model response stream was cancelled.")
    }
}

impl std::error::Error for ResponseStreamCancelled {}

/// Pass a clone of the token and call `cancel()` on the original to stop the request.
/// Cancellation returns [`ResponseStreamCancelled`] during setup or as the last stream item.
pub async fn response_stream(
    client: &Client<OpenAIConfig>,
    config: &ApiConfig,
    model: &str,
    message: &str,
    cancellation_token: CancellationToken,
) -> Result<impl Stream<Item = Result<String>>> {
    let text = message.trim();
    ensure!(!text.is_empty(), "Message must not be empty.");

    let request = config
        .response_request(model, text)?
        .stream(true)
        .build()
        .context("Failed to build the model request.")?;

    tracing::info!("Starting response stream");
    let responses = client.responses();
    let mut stream = tokio::select! {
        biased;
        _ = cancellation_token.cancelled() => return Err(ResponseStreamCancelled.into()),
        result = responses.create_stream_byot::<_, serde_json::Value>(request) => result?,
    };

    Ok(async_stream::stream! {
        while let Some(event) = tokio::select! {
            biased;
            _ = cancellation_token.cancelled() => {
                drop(stream);
                yield Err(ResponseStreamCancelled.into());
                return;
            }
            event = stream.next() => event,
        } {
            match event.and_then(super::deserialize::<ResponseStreamEvent>) {
                Ok(ResponseStreamEvent::ResponseOutputTextDelta(event)) => yield Ok(event.delta),
                Ok(ResponseStreamEvent::ResponseCompleted(event)) => {
                    if let Err(error) = super::responses::ensure_completed(&event.response) {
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

pub async fn response_stream_with_retry(
    client: &Client<OpenAIConfig>,
    config: &ApiConfig,
    model: &str,
    message: &str,
) -> Result<String> {
    let op = || async {
        let s = response_stream(client, config, model, message, CancellationToken::new()).await?;
        futures::pin_mut!(s);
        let mut output = String::new();
        while let Some(result) = s.next().await {
            match result {
                Ok(txt) => {
                    output.push_str(&txt);
                }
                Err(err) => {
                    tracing::error!("Error while reading the model response stream");
                    return Err(err);
                }
            }
        }
        Ok(output)
    };
    op.retry(ExponentialBuilder::default().with_max_times(3))
        .await
}
