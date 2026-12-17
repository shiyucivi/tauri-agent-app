use anyhow::{Context, Result, ensure};
use async_openai::{
    Client,
    config::OpenAIConfig,
    types::responses::{
        EasyInputContent, EasyInputMessage, FunctionCallOutputItemParam, FunctionToolCall,
        IncludeEnum, InputItem, Item, OutputItem, Response, Role, Tool,
    },
};

use super::{create_response, ensure_completed, extract_output_text};
use crate::api_config::ApiConfig;
use crate::tools::calculator::{CalculatorArgs, calculator};
use crate::tools::{ToolCall, ToolOutput};

impl From<&FunctionToolCall> for ToolCall {
    fn from(call: &FunctionToolCall) -> Self {
        Self {
            call_id: call.call_id.clone(),
            name: call.name.clone(),
            arguments: call.arguments.clone(),
        }
    }
}

pub(crate) fn tool_output_item(output: ToolOutput) -> serde_json::Result<InputItem> {
    let result = serde_json::to_string(&output.result)?;
    Ok(function_output_item(output.call_id, result))
}

fn function_output_item(call_id: String, output: String) -> InputItem {
    Item::FunctionCallOutput(FunctionCallOutputItemParam {
        call_id: Some(call_id),
        output: output.into(),
        id: None,
        status: None,
        name: None,
        namespace: None,
        caller: None,
    })
    .into()
}

/// Sends the full conversation history in order and returns the complete response.
/// Append `response.output.into_iter().map(InputItem::from)` before the next call.
pub async fn response_with_history(
    client: &Client<OpenAIConfig>,
    config: &ApiConfig,
    model: &str,
    messages: Vec<InputItem>,
) -> Result<Response> {
    ensure!(!messages.is_empty(), "Messages must not be empty.");
    for item in &messages {
        if let InputItem::EasyMessage(message) = item {
            let has_content = match &message.content {
                EasyInputContent::Text(text) => !text.trim().is_empty(),
                EasyInputContent::ContentList(content) => !content.is_empty(),
            };
            ensure!(has_content, "Message must not be empty.");
        }
    }
    let request = config
        .response_request(model, messages)?
        .include(vec![IncludeEnum::ReasoningEncryptedContent])
        .stream(false)
        .build()
        .context("Failed to build the model request.")?;

    tracing::info!("Starting multi-turn response");
    let response = create_response(client, request).await?;
    ensure_completed(&response)?;
    tracing::info!("Multi-turn response finished");
    Ok(response)
}

pub async fn response_text(
    client: &Client<OpenAIConfig>,
    config: &ApiConfig,
    model: &str,
    message: &str,
) -> Result<String> {
    let text = message.trim();
    ensure!(!text.is_empty(), "Message must not be empty.");
    let request = config
        .response_request(model, text)?
        .stream(false)
        .build()
        .context("Failed to build the model request.")?;

    tracing::info!("Starting single-turn response");
    let response = create_response(client, request).await?;
    let content = extract_output_text(&response)?;
    tracing::info!("Single-turn response finished");
    Ok(content)
}

/// Enables server-side web search and returns the response with any search calls and sources.
pub async fn response_with_web_search(
    client: &Client<OpenAIConfig>,
    config: &ApiConfig,
    model: &str,
    message: &str,
) -> Result<Response> {
    let text = message.trim();
    ensure!(!text.is_empty(), "Message must not be empty.");
    let request = config
        .response_request(model, text)?
        .stream(false)
        .tools(vec![Tool::WebSearch(Default::default())])
        .build()
        .context("Failed to build the model request.")?;

    tracing::info!("Starting response with web search enabled");
    let response = create_response(client, request).await?;
    ensure_completed(&response)?;
    tracing::info!("Response with web search enabled finished");
    Ok(response)
}

pub async fn response_with_tools(
    client: &Client<OpenAIConfig>,
    config: &ApiConfig,
    model: &str,
    message: &str,
    tools: Vec<Tool>,
) -> Result<String> {
    let text = message.trim();
    ensure!(!text.is_empty(), "Message must not be empty.");
    let mut input: Vec<InputItem> = vec![
        EasyInputMessage {
            role: Role::User,
            content: text.into(),
            ..Default::default()
        }
        .into(),
    ];
    let mut request = config
        .response_request(model, input.clone())?
        .include(vec![IncludeEnum::ReasoningEncryptedContent])
        .stream(false)
        .tools(tools)
        .build()
        .context("Failed to build the model request.")?;

    let response = create_response(client, request.clone()).await?;
    ensure_completed(&response)?;
    if !response
        .output
        .iter()
        .any(|item| matches!(item, OutputItem::FunctionCall(_)))
    {
        return extract_output_text(&response);
    }

    // Replay the output locally so tool calls work with response storage disabled.
    input.extend(response.output.iter().cloned().map(InputItem::from));
    for item in response.output {
        if let OutputItem::FunctionCall(call) = item {
            ensure!(
                call.name == "calculator",
                "The model requested an unsupported tool."
            );
            let args: CalculatorArgs = serde_json::from_str(&call.arguments)
                .context("Failed to parse calculator arguments.")?;
            let output = match calculator(&args.operator, args.arg1, args.arg2) {
                Ok(number) => number.to_string(),
                Err(error) => error,
            };
            input.push(function_output_item(call.call_id, output));
        }
    }
    request.input = input.into();
    request.tools = None;
    extract_output_text(&create_response(client, request).await?)
}
