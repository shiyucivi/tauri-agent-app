use anyhow::{Context, Result, anyhow, ensure};
use async_openai::{
    Client, config::OpenAIConfig, error::OpenAIError, types::responses::{
        CreateResponse, EasyInputContent, EasyInputMessage, FunctionCallOutputItemParam, FunctionToolCall, IncludeEnum, InputItem, Item, OutputItem, Response, Role, Status, Tool,
    },
};
use tracing_subscriber::registry;
use super::responses::{create_response, ensure_completed, extract_output_text};

use crate::api_config::ApiConfig;
use crate::tools::{bulitin_tools_registry};

pub async fn responses_react(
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
    let max_steps = 8;
    for step in 1..=max_steps {
        let response = create_response(client, request.clone()).await?;
        ensure_completed(&response)?;
        let calls: Vec<&FunctionToolCall> = response
            .output
            .iter()
            .filter_map(|item| match item {
                OutputItem::FunctionCall(call) => Some(call),
                _ => None,
            })
            .collect();
        if calls.is_empty() {
            return Ok(response);
        }
        if step == max_steps {
            break;
        }

        input.extend(response.output.iter().cloned().map(InputItem::from));
        for call in calls {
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
        request.input = input.clone().into();
    }

    Err(anyhow!(
        "Model still requested tool calls after {max_steps} response rounds."
    ))
}

#[cfg(test)]
#[path = "../../tests/support/responses.rs"]
mod fixtures;

#[cfg(test)]
mod tests {
    use super::{fixtures, responses_react};
    use serde_json::{Value, json};

    #[tokio::test]
    async fn replays_tool_outputs_and_handles_the_last_round() {
        for finishes_at_limit in [true, false] {
            let responses = (1..=8)
                .map(|round| {
                    let body = if round == 8 && finishes_at_limit {
                        fixtures::response(json!("Done"))
                    } else {
                        let mut body = fixtures::response(Value::Null);
                        body["output"] = json!([{
                            "type": "function_call",
                            "id": format!("fc-{round}"),
                            "call_id": format!("call-{round}"),
                            "name": "calculator",
                            "arguments": r#"{"operator":"add","arg1":2,"arg2":3}"#
                        }]);
                        body
                    };
                    ("200 OK".into(), "application/json".into(), body.to_string())
                })
                .collect();
            let (base_url, server) = fixtures::mock_responses(responses).await;
            let config = fixtures::config(base_url);
            let client = config.create_client().unwrap();
            let result = responses_react(&client, &config, "test-model", "Add 2 and 3").await;
            if finishes_at_limit {
                assert_eq!(result.unwrap().output_text().as_deref(), Some("Done"));
            } else {
                assert_eq!(
                    result.unwrap_err().to_string(),
                    "Model still requested tool calls after 8 response rounds."
                );
            }

            let requests = server.await.unwrap();
            assert_eq!(requests.len(), 8);
            for (index, (_, request)) in requests.iter().enumerate() {
                let input = request["input"].as_array().unwrap();
                assert_eq!(input.len(), 1 + 2 * index);
                for (round, pair) in input[1..].chunks_exact(2).enumerate() {
                    let call_id = format!("call-{}", round + 1);
                    assert_eq!(pair[0]["type"], "function_call");
                    assert_eq!(pair[0]["call_id"], call_id);
                    assert_eq!(pair[1]["type"], "function_call_output");
                    assert_eq!(pair[1]["call_id"], call_id);
                    let output: Value =
                        serde_json::from_str(pair[1]["output"].as_str().unwrap()).unwrap();
                    assert_eq!(output["data"], json!(5.0));
                }
            }
        }
    }
}