use crate::api_config::ApiConfig;
use anyhow::{Context, Result, anyhow, ensure};
use async_openai::{Client, config::OpenAIConfig, types::responses::ResponseStreamEvent};
use backon::{ExponentialBuilder, Retryable};
use futures::{Stream, StreamExt};

pub async fn stream_response(
    client: &Client<OpenAIConfig>,
    config: &ApiConfig,
    model: &str,
    message: &str,
) -> Result<impl Stream<Item = Result<String>>> {
    let text = message.trim();
    ensure!(!text.is_empty(), "Message must not be empty.");

    let request = config
        .response_request(model, text)?
        .stream(true)
        .build()
        .context("Failed to build the model request.")?;

    tracing::info!("Starting response stream");
    let mut stream = client
        .responses()
        .create_stream_byot::<_, serde_json::Value>(request)
        .await?;

    Ok(async_stream::stream! {
        while let Some(event) = stream.next().await {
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

pub async fn stream_response_with_retry(
    client: &Client<OpenAIConfig>,
    config: &ApiConfig,
    model: &str,
    message: &str,
) -> Result<String> {
    let op = || async {
        let s = stream_response(client, config, model, message).await?;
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
