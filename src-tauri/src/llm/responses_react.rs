use anyhow::{Context, Result, anyhow, ensure};
use async_openai::{
    Client,
    config::OpenAIConfig,
    error::OpenAIError,
    types::responses::{
        CreateResponse, EasyInputContent, EasyInputMessage, FunctionCallOutputItemParam,
        IncludeEnum, InputItem, Item, OutputItem, Response, Role, Status, Tool,
    },
};
use tracing_subscriber::registry;
use super::responses::{create_response, ensure_completed, extract_output_text};

use crate::api_config::ApiConfig;
use crate::tools::{bulitin_tools_registry};

async fn responses_react(
    client: &Client<OpenAIConfig>,
    config: &ApiConfig,
    model: &str,
    message: &str,
) -> Result<Response> {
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
    let registry = bulitin_tools_registry();
    let tools: Vec<Tool> = registry.values().filter_map(|t| match t.definition() {
        Ok(def) => Some(def),
        Err(e) => {
            tracing::warn!("skip tool {}: {e}", t.name());
            None
        }
    }).collect();
    let mut request = config
        .response_request(model, input.clone())?
        .include(vec![IncludeEnum::ReasoningEncryptedContent])
        .stream(false)
        .tools(tools)
        .build()
        .context("Failed to build the model request.")?;
    let max_step = 8;
    loop {
        let response = create_response(client, request.clone()).await?;
        ensure_completed(&response)?;
        if !response
            .output
            .iter()
            .any(|item| matches!(item, OutputItem::FunctionCall(_)))
            {
                return Ok(response);
            }
        input.extend(response.output.iter().cloned().map(InputItem::from));
        for item in &response.output {
            if let OutputItem::FunctionCall(call) = item {
                let tool_call = registry
                    .get::<String>(&call.name);
                let args_raw = &call.arguments;
                let output: String = match tool_call {
                    Some(tool) => {
                        let call_res = tool.execute(&args_raw).await;
                        match call_res {
                            Ok(res) => serde_json::to_string(&res)
                                .unwrap_or("call output serialize falied".to_string()),
                            Err(e) => e.to_string()
                        }
                    },
                    None => {
                       let msg = format!("tool execute error: {}", call.name);
                       msg
                    }
                };
                input.push(
                    Item::FunctionCallOutput(FunctionCallOutputItemParam {
                        call_id: Some((&call.call_id).to_string()),
                        output: output.into(),
                        id: None,
                        status: None,
                        name: None,
                        namespace: None,
                        caller: None,
                    }).into(),
                );
            } 
        }    
        return Ok(response);
    }
}