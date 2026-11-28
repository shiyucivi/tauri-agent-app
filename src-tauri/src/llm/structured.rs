use std::time::Duration;

use anyhow::{Context, Result, anyhow, ensure};
use async_openai::{
    Client,
    error::OpenAIError,
    types::chat::{
        ChatCompletionRequestUserMessage, CreateChatCompletionRequestArgs, ResponseFormat,
        ResponseFormatJsonSchema,
    },
};

use crate::{api_config::ApiConfig, models::action_plan::ActionPlan};

pub async fn chat_complete_structured(config: ApiConfig, message: String) -> Result<ActionPlan> {
    let text = message.trim();
    ensure!(!text.is_empty(), "消息不能为空。");
    let client = Client::with_config(config.to_openai_config().map_err(anyhow::Error::msg)?);

    let schema = schemars::schema_for!(ActionPlan);
    let schema_json = schema.as_value().clone();
    let format_setting = ResponseFormat::JsonSchema {
        json_schema: ResponseFormatJsonSchema {
            description: Some(
                "A step-by-step agent action plan with difficulty and time estimate".into(),
            ),
            name: "action_plan".into(),
            schema: schema_json,
            strict: Some(true),
        },
    };

    let request = CreateChatCompletionRequestArgs::default()
        .model(config.model.trim())
        .messages([ChatCompletionRequestUserMessage::from(text).into()])
        .response_format(format_setting)
        .stream(false)
        .build()
        .context("无法构造模型请求。")?;

    tracing::info!("Starting single-turn completion");
    let chat = client.chat();
    let response = match tokio::time::timeout(Duration::from_secs(120), chat.create(request)).await
    {
        Ok(Ok(response)) => response,
        Ok(Err(error)) => {
            let message = match &error {
                OpenAIError::ApiError(error) => format!(
                    "模型 API 返回错误（HTTP {}），请检查模型配置、额度或服务状态。",
                    error.status_code.as_u16()
                ),
                OpenAIError::JSONDeserialize(..) => "模型 API 响应格式不符合 OpenAI 标准。".into(),
                OpenAIError::Reqwest(_) => "无法连接模型 API，请检查地址和网络。".into(),
                _ => "模型调用失败，请检查配置后重试。".into(),
            };
            tracing::warn!("{message}");
            return Err(anyhow!(error).context(message));
        }
        Err(error) => {
            tracing::warn!("Single-turn completion timed out");
            return Err(anyhow!(error).context("模型请求超时，请稍后重试。"));
        }
    };
    let content = response
        .choices
        .into_iter()
        .next()
        .and_then(|choice| choice.message.content)
        .filter(|content| !content.trim().is_empty())
        .with_context(|| {
            tracing::warn!("Model returned no text");
            "模型未返回文字内容。"
        })?;
    let plan = serde_json::from_str(&content).context("无法解析模型返回的行动计划。")?;
    tracing::info!("Single-turn completion finished");
    Ok(plan)
}
