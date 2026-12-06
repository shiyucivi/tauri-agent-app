use std::time::Duration;

use async_openai::types::responses::InputItem;
use serde_json::{Value, json};
use tauri_agent_app_lib::{
    api_config::ApiConfig,
    commands::{ChatStreamEvent, chat_stream},
    llm::{
        complete::{chat, chat_complete, chat_complete_with_tools},
        structured::chat_complete_structured,
    },
    tools::builtin_tools,
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
    task::JoinHandle,
    time::timeout,
};

async fn mock_api(status: &str, body: Value) -> (String, JoinHandle<(String, Value)>) {
    mock_response(status, "application/json", body.to_string()).await
}

async fn mock_stream(chunks: Vec<Value>) -> (String, JoinHandle<(String, Value)>) {
    let mut body = String::new();
    for chunk in chunks {
        body.push_str(&format!(
            "event: {}\ndata: {chunk}\n\n",
            chunk["type"].as_str().unwrap_or("message")
        ));
    }
    mock_response("200 OK", "text/event-stream", body).await
}

async fn mock_response(
    status: &str,
    content_type: &str,
    body: String,
) -> (String, JoinHandle<(String, Value)>) {
    let (base_url, server) = mock_responses(vec![(status.into(), content_type.into(), body)]).await;
    (
        base_url,
        tokio::spawn(async move { server.await.unwrap().pop().unwrap() }),
    )
}

async fn mock_responses(
    responses: Vec<(String, String, String)>,
) -> (String, JoinHandle<Vec<(String, Value)>>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base_url = format!("http://{}/v1///", listener.local_addr().unwrap());
    let server = tokio::spawn(async move {
        timeout(Duration::from_secs(5), async move {
            let mut requests = Vec::new();
            for (status, content_type, body) in responses {
            let (mut stream, _) = listener.accept().await.unwrap();
            let mut bytes = Vec::new();
            let mut buffer = [0u8; 4096];
            let header_end = loop {
                let count = stream.read(&mut buffer).await.unwrap();
                assert!(count > 0, "request ended before headers");
                bytes.extend_from_slice(&buffer[..count]);
                if let Some(end) = bytes.windows(4).position(|chunk| chunk == b"\r\n\r\n") {
                    break end + 4;
                }
            };
            let headers = String::from_utf8(bytes[..header_end].to_vec()).unwrap();
            let length: usize = headers
                .lines()
                .filter_map(|line| line.split_once(':'))
                .find(|(name, _)| name.eq_ignore_ascii_case("content-length"))
                .unwrap().1.trim().parse().unwrap();
            while bytes.len() < header_end + length {
                let count = stream.read(&mut buffer).await.unwrap();
                assert!(count > 0, "request ended before body");
                bytes.extend_from_slice(&buffer[..count]);
            }
            let request = serde_json::from_slice(&bytes[header_end..header_end + length]).unwrap();
            let response = format!(
                "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            stream.write_all(response.as_bytes()).await.unwrap();
            stream.shutdown().await.unwrap();
                requests.push((headers, request));
            }
            requests
        }).await.expect("mock API timed out")
    });
    (base_url, server)
}

fn config(base_url: String) -> ApiConfig {
    ApiConfig {
        base_url,
        api_key: "test-key-not-real".into(),
        model: " test-model ".into(),
        system_prompt: String::new(),
    }
}

fn response(content: Value) -> Value {
    let content = content
        .as_str()
        .map(|text| {
            json!({
                "type": "output_text", "text": text, "annotations": []
            })
        })
        .into_iter()
        .collect::<Vec<_>>();
    json!({
        "id": "resp-test", "object": "response", "status": "completed",
        "created_at": 0, "model": "test-model",
        "parallel_tool_calls": false, "tool_choice": "auto", "tools": [],
        "tool_usage": {},
        "usage": {
            "input_tokens": 57, "input_tokens_details": {"cached_tokens": 0},
            "output_tokens": 44, "output_tokens_details": {"reasoning_tokens": 0},
            "total_tokens": 101,
            "x_details": [{"input_tokens": 57, "output_tokens": 44,
                           "total_tokens": 101, "x_billing_type": "response_api"}]
        },
        "output": [{
            "type": "message", "id": "msg-test", "status": "completed",
            "role": "assistant", "content": content
        }]
    })
}

fn action_plan(goal: &str) -> Value {
    json!({
        "goal": goal,
        "steps": [{
            "index": 1,
            "description": "完成目标",
            "tool_hint": null
        }],
        "difficulty": "Easy",
        "estimated_minutes": 5
    })
}

fn gaia_problem() -> tauri_agent_app_lib::gaia::models::GaiaRow {
    tauri_agent_app_lib::gaia::models::GaiaRow {
        task_id: "gaia-test".into(),
        question: "What is the capital of France?".into(),
        level: "1".into(),
        final_answer: "Paris".into(),
    }
}

#[tokio::test]
async fn gaia_evaluation_uses_config_and_does_not_leak_the_reference_answer() {
    use tauri_agent_app_lib::gaia::{evaluate::evaluate_single_gaia, solver::GAIA_PROMPT};

    let output = json!({
        "is_solvable": true, "unsolvable_reason": "", "final_answer": " PARIS! "
    });
    let (base_url, server) = mock_api("200 OK", response(json!(output.to_string()))).await;
    let result = evaluate_single_gaia(config(base_url), gaia_problem()).await;
    assert!(result.correct);
    assert_eq!(result.task_id, "gaia-test");
    assert_eq!(result.model, "test-model");
    assert_eq!(result.answer, "Paris");
    assert_eq!(result.prediction.as_deref(), Some(" PARIS! "));
    assert_eq!(result.is_solvable, Some(true));
    assert!(result.unsolvable_reason.is_none());
    assert!(result.error.is_none());

    let (headers, request) = server.await.unwrap();
    assert!(headers.starts_with("POST /v1/responses HTTP/1.1\r\n"));
    assert!(
        headers
            .to_ascii_lowercase()
            .contains("authorization: bearer test-key-not-real")
    );
    assert_eq!(request["model"], "test-model");
    assert_eq!(request["stream"], false);
    assert_eq!(request["input"], "What is the capital of France?");
    assert_eq!(request["instructions"], GAIA_PROMPT);
    assert_eq!(request["store"], false);
    let format = &request["text"]["format"];
    assert_eq!(format["type"], "json_schema");
    assert_eq!(format["strict"], true);
    assert_eq!(format["schema"]["additionalProperties"], false);
}

#[tokio::test]
async fn gaia_evaluation_distinguishes_wrong_answers_from_unsolvable_questions() {
    use tauri_agent_app_lib::gaia::evaluate::evaluate_single_gaia;

    for (solvable, reason, answer) in [
        (true, "", "London"),
        (false, "Required attachment is unavailable", ""),
    ] {
        let output = json!({
            "is_solvable": solvable, "unsolvable_reason": reason, "final_answer": answer
        });
        let (base_url, server) = mock_api("200 OK", response(json!(output.to_string()))).await;
        let result = evaluate_single_gaia(config(base_url), gaia_problem()).await;
        assert!(!result.correct);
        assert_eq!(result.is_solvable, Some(solvable));
        assert_eq!(result.prediction.as_deref(), Some(answer));
        assert_eq!(
            result.unsolvable_reason.as_deref(),
            (!solvable).then_some(reason)
        );
        assert!(result.error.is_none());
        server.await.unwrap();
    }
}

#[tokio::test]
async fn gaia_evaluation_records_invalid_output_and_api_errors() {
    use tauri_agent_app_lib::gaia::evaluate::evaluate_single_gaia;

    let mut truncated = response(json!("{}"));
    truncated["status"] = json!("incomplete");
    truncated["incomplete_details"] = json!({"reason": "max_output_tokens"});
    for (status, body) in [
        ("200 OK", response(json!("not JSON"))),
        (
            "200 OK",
            response(json!(
                r#"{"is_solvable":true,"unsolvable_reason":"","final_answer":""}"#
            )),
        ),
        (
            "200 OK",
            response(json!(
                r#"{"is_solvable":false,"unsolvable_reason":"","final_answer":"Paris"}"#
            )),
        ),
        ("200 OK", response(Value::Null)),
        ("200 OK", truncated),
        ("200 OK", {
            let mut empty = response(Value::Null);
            empty["output"] = json!([]);
            empty
        }),
        (
            "400 Bad Request",
            json!({"error":{"message":"invalid schema", "type":"invalid_request_error"}}),
        ),
    ] {
        let (base_url, server) = mock_api(status, body).await;
        let result = evaluate_single_gaia(config(base_url), gaia_problem()).await;
        assert!(!result.correct);
        assert_eq!(result.answer, "Paris");
        assert!(result.error.is_some(), "expected evaluation error");
        assert!(result.is_solvable.is_none());
        assert!(result.prediction.is_none());
        server.await.unwrap();
    }
}

#[tokio::test]
async fn gaia_evaluation_records_refusals_without_attempting_to_parse_json() {
    use tauri_agent_app_lib::gaia::evaluate::evaluate_single_gaia;

    let mut filtered = response(Value::Null);
    filtered["status"] = json!("incomplete");
    filtered["incomplete_details"] = json!({"reason": "content_filter"});
    let mut refused = response(Value::Null);
    refused["output"][0]["content"] =
        json!([{"type": "refusal", "refusal": "Cannot answer this question"}]);
    for body in [filtered, refused] {
        let (base_url, server) = mock_api("200 OK", body).await;
        let result = evaluate_single_gaia(config(base_url), gaia_problem()).await;
        assert!(!result.correct);
        assert_eq!(result.is_solvable, Some(false));
        assert!(!result.unsolvable_reason.unwrap().is_empty());
        assert!(result.error.is_none());
        server.await.unwrap();
    }
}

#[tokio::test]
async fn chat_sends_ordered_history_and_preserves_message_content() {
    let messages = json!([
        {"role": "system", "content": "你是一位助手。"},
        {"role": "developer", "content": "记住用户提供的信息。"},
        {"role": "user", "content": " 我叫小明。\n "},
        {"role": "assistant", "content": " 你好，小明！ "},
        {"role": "user", "content": "我叫什么名字？"}
    ]);
    let expected = " 你叫小明。\n ";
    let (base_url, server) = mock_api("200 OK", response(json!(expected))).await;
    let mut api = config(base_url);
    api.system_prompt = " 请用中文回答。 ".into();
    let reply = chat(api, serde_json::from_value(messages.clone()).unwrap())
        .await
        .unwrap();
    assert_eq!(reply.output_text().as_deref(), Some(expected));
    assert_eq!(reply.id, "resp-test");

    let (headers, request) = server.await.unwrap();
    assert!(headers.starts_with("POST /v1/responses HTTP/1.1\r\n"));
    assert_eq!(request["model"], "test-model");
    assert_eq!(request["instructions"], "请用中文回答。");
    assert_eq!(request["stream"], false);
    assert_eq!(request["store"], false);
    assert_eq!(request["include"], json!(["reasoning.encrypted_content"]));
    assert!(request.get("previous_response_id").is_none());
    assert!(request.get("messages").is_none());
    let input = request["input"].as_array().unwrap();
    let history = messages.as_array().unwrap();
    assert_eq!(input.len(), history.len());
    for (actual, expected) in input.iter().zip(history) {
        assert_eq!(actual["role"], expected["role"]);
        assert_eq!(actual["content"], expected["content"]);
    }
}

#[tokio::test]
async fn chat_validates_history_and_config_before_sending() {
    for (messages, expected) in [
        (json!([]), "Messages must not be empty."),
        (
            json!([{"role": "user", "content": " \n\t "}]),
            "Message must not be empty.",
        ),
        (
            json!([
                {"role": "user", "content": "你好"},
                {"role": "assistant", "content": []},
                {"role": "user", "content": "继续"}
            ]),
            "Message must not be empty.",
        ),
    ] {
        let error = chat(
            config("http://127.0.0.1:1/v1".into()),
            serde_json::from_value(messages).unwrap(),
        )
        .await
        .unwrap_err();
        assert_eq!(error.to_string(), expected);
    }

    let messages: Vec<InputItem> =
        serde_json::from_value(json!([{"role": "user", "content": "你好"}])).unwrap();
    let error = chat(config("ftp://example.com/v1".into()), messages)
        .await
        .unwrap_err();
    assert!(error.to_string().contains("API URL"));
}

#[tokio::test]
async fn chat_replays_output_items_and_returns_tool_only_responses() {
    let mut first = response(Value::Null);
    first["output"] = json!([
        {"type": "reasoning", "id": "reasoning-test", "summary": [],
         "encrypted_content": "encrypted-thought"},
        {"type": "function_call", "id": "fc-1", "call_id": "call-1", "name": "calculator",
         "arguments": r#"{"operator":"multiply","arg1":2,"arg2":3}"#}
    ]);
    let (base_url, server) = mock_responses(vec![
        (
            "200 OK".into(),
            "application/json".into(),
            first.to_string(),
        ),
        (
            "200 OK".into(),
            "application/json".into(),
            response(json!("6")).to_string(),
        ),
    ])
    .await;
    let api = config(base_url);
    let initial = json!({"role": "user", "content": "计算 2 * 3"});
    let mut history: Vec<InputItem> = vec![serde_json::from_value(initial.clone()).unwrap()];
    let reply = chat(api.clone(), history.clone()).await.unwrap();
    assert!(reply.output_text().is_none());
    assert_eq!(
        serde_json::to_value(&reply.output).unwrap(),
        first["output"]
    );
    history.extend(reply.output.into_iter().map(InputItem::from));
    let tool_result = json!({"type": "function_call_output", "call_id": "call-1", "output": "6"});
    history.push(serde_json::from_value(tool_result.clone()).unwrap());
    let reply = chat(api, history).await.unwrap();
    assert_eq!(reply.output_text().as_deref(), Some("6"));

    let requests = server.await.unwrap();
    for (_, request) in &requests {
        assert_eq!(request["store"], false);
        assert_eq!(request["include"], json!(["reasoning.encrypted_content"]));
        assert!(request.get("previous_response_id").is_none());
    }
    let input = requests[1].1["input"].as_array().unwrap();
    assert_eq!(input.len(), 4);
    assert_eq!(input[0]["role"], initial["role"]);
    assert_eq!(input[0]["content"], initial["content"]);
    assert_eq!(input[1], first["output"][0]);
    assert_eq!(input[2], first["output"][1]);
    assert_eq!(input[3], tool_result);
}

#[tokio::test]
async fn chat_rejects_failed_and_incomplete_responses() {
    for status in ["failed", "incomplete", "cancelled"] {
        let mut body = response(json!("部分回复"));
        body["status"] = json!(status);
        let (base_url, server) = mock_api("200 OK", body).await;
        let messages =
            serde_json::from_value(json!([{"role": "user", "content": "你好"}])).unwrap();
        let error = chat(config(base_url), messages).await.unwrap_err();
        assert!(error.to_string().contains("did not complete"));
        server.await.unwrap();
    }
}

#[tokio::test]
async fn sdk_sends_one_non_streaming_user_message_and_returns_text() {
    let expected = " 模型回复\n保留原始格式。 ";
    let (base_url, server) = mock_api("200 OK", response(json!(expected))).await;
    let reply = chat_complete(config(base_url), " 你好 ").await.unwrap();
    assert_eq!(reply, expected);
    let (headers, request) = server.await.unwrap();
    assert!(headers.starts_with("POST /v1/responses HTTP/1.1\r\n"));
    assert!(
        headers
            .to_ascii_lowercase()
            .contains("authorization: bearer test-key-not-real\r\n")
    );
    assert_eq!(request["model"], "test-model");
    assert_eq!(request["stream"], false);
    assert!(request.get("response_format").is_none());
    assert!(request.get("messages").is_none());
    assert!(request.get("instructions").is_none());
    assert!(request.get("text").is_none());
    assert_eq!(request["input"], "你好");
    assert_eq!(request["store"], false);
}

#[tokio::test]
async fn completion_sends_the_frontend_system_prompt_as_instructions() {
    let (base_url, server) = mock_api("200 OK", response(json!("模型回复"))).await;
    let api: ApiConfig = serde_json::from_value(json!({
        "baseUrl": base_url,
        "apiKey": "test-key-not-real",
        "model": "test-model",
        "systemPrompt": "  请使用中文回答。\n保持简洁。  "
    }))
    .unwrap();
    assert_eq!(chat_complete(api, " 你好 ").await.unwrap(), "模型回复");
    let (_, request) = server.await.unwrap();
    assert_eq!(request["instructions"], "请使用中文回答。\n保持简洁。");
    assert_eq!(request["input"], "你好");
}

#[tokio::test]
async fn supports_keyless_local_services() {
    let (base_url, server) = mock_api("200 OK", response(json!("本地回复"))).await;
    let mut api = config(base_url);
    api.api_key.clear();
    assert_eq!(chat_complete(api, "你好").await.unwrap(), "本地回复");
    server.await.unwrap();
}

#[tokio::test]
async fn accepts_standard_responses_without_qwen_tool_usage() {
    let mut body = response(json!("标准回复"));
    body.as_object_mut().unwrap().remove("tool_usage");
    let (base_url, server) = mock_api("200 OK", body).await;
    assert_eq!(
        chat_complete(config(base_url), "你好").await.unwrap(),
        "标准回复"
    );
    server.await.unwrap();
}

#[tokio::test]
async fn still_rejects_malformed_nonempty_tool_usage_without_exposing_response_body() {
    let mut body = response(json!("test-key-not-real"));
    body["tool_usage"] = json!({"unexpected": "test-key-not-real"});
    let (base_url, server) = mock_api("200 OK", body).await;
    let error = chat_complete(config(base_url), "你好").await.unwrap_err();
    assert!(error.to_string().contains("response format"));
    assert!(!format!("{error:#}").contains("test-key-not-real"));
    server.await.unwrap();
}

#[tokio::test]
async fn returns_api_status_without_exposing_server_body_or_key() {
    let (base_url, server) = mock_api(
        "401 Unauthorized",
        json!({
            "error": { "message": "rejected test-key-not-real", "type": "authentication_error" }
        }),
    )
    .await;
    let error = chat_complete(config(base_url), "你好")
        .await
        .unwrap_err()
        .to_string();
    assert!(error.contains("401"));
    assert!(!error.contains("test-key-not-real"));
    assert!(!error.contains("rejected"));
    server.await.unwrap();
}

#[tokio::test]
async fn rejects_malformed_api_responses() {
    let (base_url, server) = mock_api("200 OK", json!({"unexpected": "test-key-not-real"})).await;
    let error = chat_complete(config(base_url), "你好")
        .await
        .unwrap_err()
        .to_string();
    assert!(error.contains("response format"));
    assert!(!error.contains("test-key-not-real"));
    server.await.unwrap();
}

#[tokio::test]
async fn rejects_responses_without_text() {
    let mut empty_output = response(json!("unused"));
    empty_output["output"] = json!([]);
    for body in [empty_output, response(Value::Null), response(json!("  "))] {
        let (base_url, server) = mock_api("200 OK", body).await;
        let error = chat_complete(config(base_url), "你好")
            .await
            .unwrap_err()
            .to_string();
        assert_eq!(error, "The model returned no text.");
        server.await.unwrap();
    }
}

#[tokio::test]
async fn completion_collects_text_parts_and_ignores_reasoning() {
    let mut body = response(json!("第一段"));
    body["output"][0]["content"]
        .as_array_mut()
        .unwrap()
        .push(json!({
            "type": "output_text", "text": "第二段", "annotations": []
        }));
    body["output"].as_array_mut().unwrap().insert(
        0,
        json!({
            "type": "reasoning", "id": "reasoning-test", "summary": []
        }),
    );
    let (base_url, server) = mock_api("200 OK", body).await;
    assert_eq!(
        chat_complete(config(base_url), "你好").await.unwrap(),
        "第一段第二段"
    );
    server.await.unwrap();
}

#[tokio::test]
async fn completion_rejects_failed_and_incomplete_responses_with_partial_text() {
    for status in ["failed", "incomplete", "cancelled"] {
        let mut body = response(json!("部分回复"));
        body["status"] = json!(status);
        if status == "failed" {
            body["error"] = json!({"code": "server_error", "message": "test-key-not-real"});
        }
        let (base_url, server) = mock_api("200 OK", body).await;
        let error = chat_complete(config(base_url), "你好")
            .await
            .unwrap_err()
            .to_string();
        assert!(!error.contains("test-key-not-real"));
        assert!(!error.contains("部分回复"));
        server.await.unwrap();
    }
}

#[tokio::test]
async fn tool_completion_replays_reasoning_and_returns_each_calculator_result() {
    let mut first = response(Value::Null);
    first["output"] = json!([
        {"type": "reasoning", "id": "reasoning-test", "summary": [], "encrypted_content": "encrypted-thought"},
        {"type": "function_call", "id": "fc-1", "call_id": "call-1", "name": "calculator",
         "arguments": r#"{"operator":"multiply","arg1":2,"arg2":3}"#},
        {"type": "function_call", "id": "fc-2", "call_id": "call-2", "name": "calculator",
         "arguments": r#"{"operator":"divide","arg1":1,"arg2":0}"#}
    ]);
    let final_reply = "6；除数不能为零。";
    let (base_url, server) = mock_responses(vec![
        (
            "200 OK".into(),
            "application/json".into(),
            first.to_string(),
        ),
        (
            "200 OK".into(),
            "application/json".into(),
            response(json!(final_reply)).to_string(),
        ),
    ])
    .await;
    let mut api = config(base_url);
    api.system_prompt = "请调用计算器。".into();
    assert_eq!(
        chat_complete_with_tools(api, " 计算乘法和除法 ", builtin_tools())
            .await
            .unwrap(),
        final_reply
    );
    let requests = server.await.unwrap();
    for (headers, request) in &requests {
        assert!(headers.starts_with("POST /v1/responses HTTP/1.1\r\n"));
        assert_eq!(request["store"], false);
        assert_eq!(request["stream"], false);
        assert_eq!(request["instructions"], "请调用计算器。");
        assert!(request.get("previous_response_id").is_none());
        assert!(request.get("messages").is_none());
    }
    let initial = &requests[0].1;
    assert_eq!(initial["tools"][0]["type"], "function");
    assert_eq!(initial["tools"][0]["name"], "calculator");
    assert_eq!(
        initial["tools"][0]["parameters"]["additionalProperties"],
        false
    );
    assert!(initial["tools"][0].get("function").is_none());
    assert_eq!(initial["include"], json!(["reasoning.encrypted_content"]));
    let followup = &requests[1].1;
    assert!(followup.get("tools").is_none());
    let input = followup["input"].as_array().unwrap();
    assert_eq!(input[0]["role"], "user");
    assert_eq!(input[0]["content"], "计算乘法和除法");
    assert_eq!(input[1], first["output"][0]);
    assert_eq!(input[2], first["output"][1]);
    assert_eq!(input[3], first["output"][2]);
    assert_eq!(
        input[4],
        json!({"type": "function_call_output", "call_id": "call-1", "output": "6"})
    );
    assert_eq!(
        input[5],
        json!({"type": "function_call_output", "call_id": "call-2", "output": "Cant divide by zero"})
    );
}

#[tokio::test]
async fn tool_completion_handles_direct_answers_and_rejects_invalid_calls() {
    let (base_url, server) = mock_api("200 OK", response(json!("直接回答"))).await;
    assert_eq!(
        chat_complete_with_tools(config(base_url), "你好", builtin_tools())
            .await
            .unwrap(),
        "直接回答"
    );
    server.await.unwrap();
    for (name, arguments, expected) in [
        ("unknown", "{}", "unsupported tool"),
        ("calculator", "invalid-json", "calculator arguments"),
    ] {
        let mut body = response(Value::Null);
        body["output"] = json!([{"type": "function_call", "call_id": "call-1", "name": name, "arguments": arguments}]);
        let (base_url, server) = mock_api("200 OK", body).await;
        let error = chat_complete_with_tools(config(base_url), "你好", builtin_tools())
            .await
            .unwrap_err()
            .to_string();
        assert!(error.contains(expected));
        server.await.unwrap();
    }
}

#[tokio::test]
async fn validates_message_and_config_before_sending() {
    let error = chat_complete(config("http://127.0.0.1:1/v1".into()), " \n ")
        .await
        .unwrap_err()
        .to_string();
    assert_eq!(error, "Message must not be empty.");
    let error = chat_complete(config("ftp://example.com/v1".into()), "你好")
        .await
        .unwrap_err()
        .to_string();
    assert!(error.contains("API URL"));
}

#[tokio::test]
async fn structured_completion_still_returns_an_action_plan() {
    let expected = action_plan("测试目标");
    let (base_url, server) = mock_api("200 OK", response(json!(expected.to_string()))).await;
    let mut api = config(base_url);
    api.system_prompt = "请生成清晰的行动计划。".into();
    let plan = chat_complete_structured(api, "你好").await.unwrap();
    assert_eq!(serde_json::to_value(plan).unwrap(), expected);
    let (_, request) = server.await.unwrap();
    assert_eq!(request["text"]["format"]["type"], "json_schema");
    assert_eq!(request["text"]["format"]["name"], "action_plan");
    assert_eq!(request["text"]["format"]["strict"], true);
    assert!(request.get("response_format").is_none());
    assert_eq!(request["instructions"], "请生成清晰的行动计划。");
    assert_eq!(request["input"], "你好");
}

#[tokio::test]
async fn rejects_invalid_action_plans_and_preserves_the_parse_error() {
    for content in ["not-json", r#"{"goal":"缺少必填字段"}"#] {
        let (base_url, server) = mock_api("200 OK", response(json!(content))).await;
        let error = chat_complete_structured(config(base_url), "你好")
            .await
            .unwrap_err();
        assert_eq!(
            error.to_string(),
            "Failed to parse the action plan returned by the model."
        );
        assert!(error.downcast_ref::<serde_json::Error>().is_some());
        server.await.unwrap();
    }
}

fn chunk(content: Value) -> Value {
    json!({
        "type": "response.output_text.delta", "sequence_number": 1,
        "item_id": "msg-test", "output_index": 0, "content_index": 0, "delta": content
    })
}

fn completed() -> Value {
    json!({"type": "response.completed", "sequence_number": 2, "response": response(Value::Null)})
}

fn channel() -> (
    tauri::ipc::Channel<ChatStreamEvent>,
    std::sync::mpsc::Receiver<Value>,
) {
    let (sender, receiver) = std::sync::mpsc::channel();
    let channel = tauri::ipc::Channel::new(move |body| {
        let tauri::ipc::InvokeResponseBody::Json(body) = body else {
            panic!("expected JSON channel messages");
        };
        sender.send(serde_json::from_str(&body).unwrap()).unwrap();
        Ok(())
    });
    (channel, receiver)
}

#[tokio::test]
async fn streaming_command_forwards_each_fragment_and_then_done() {
    let (base_url, server) = mock_stream(vec![
        json!({"type": "response.created", "sequence_number": 0, "response": response(Value::Null)}),
        json!({"type": "response.reasoning_summary_text.delta", "sequence_number": 1,
               "item_id": "reasoning-test", "output_index": 0, "summary_index": 0, "delta": "内部思考"}),
        chunk(json!("你好")),
        chunk(json!("，世界")),
        completed(),
    ])
    .await;
    let (channel, events) = channel();
    let mut api = config(base_url);
    api.system_prompt = "请用中文简洁回答。".into();
    chat_stream(api, " 测试 ".into(), channel).await.unwrap();
    assert_eq!(
        events.try_iter().collect::<Vec<_>>(),
        vec![
            json!({ "type": "delta", "content": "你好" }),
            json!({ "type": "delta", "content": "，世界" }),
            json!({ "type": "done" }),
        ]
    );
    let (headers, request) = server.await.unwrap();
    assert!(headers.starts_with("POST /v1/responses HTTP/1.1\r\n"));
    assert_eq!(request["stream"], true);
    assert_eq!(request["store"], false);
    assert_eq!(request["instructions"], "请用中文简洁回答。");
    assert_eq!(request["input"], "测试");
}

#[tokio::test]
async fn streaming_command_reports_safe_errors_after_partial_output() {
    let (base_url, server) = mock_stream(vec![
        chunk(json!("部分回复")),
        json!({ "unexpected": "test-key-not-real" }),
    ])
    .await;
    let (channel, events) = channel();
    chat_stream(config(base_url), "测试".into(), channel)
        .await
        .unwrap();
    let events = events.try_iter().collect::<Vec<_>>();
    assert_eq!(events.len(), 2);
    assert_eq!(events[0], json!({ "type": "delta", "content": "部分回复" }));
    assert_eq!(events[1]["type"], "error");
    assert!(
        events[1]["message"]
            .as_str()
            .unwrap()
            .contains("response format")
    );
    assert!(!events[1].to_string().contains("test-key-not-real"));
    server.await.unwrap();
}

#[tokio::test]
async fn streaming_command_reports_authentication_failures_without_server_details() {
    let (base_url, server) = mock_api(
        "401 Unauthorized",
        json!({
            "error": { "message": "rejected test-key-not-real", "type": "authentication_error" }
        }),
    )
    .await;
    let (channel, events) = channel();
    chat_stream(config(base_url), "测试".into(), channel)
        .await
        .unwrap();
    let events = events.try_iter().collect::<Vec<_>>();
    assert_eq!(events.len(), 1);
    assert_eq!(events[0]["type"], "error");
    assert!(events[0]["message"].as_str().unwrap().contains("401"));
    assert!(!events[0].to_string().contains("test-key-not-real"));
    server.await.unwrap();
}

#[tokio::test]
async fn streaming_command_rejects_an_empty_reply() {
    let (base_url, server) = mock_stream(vec![completed()]).await;
    let (channel, events) = channel();
    chat_stream(config(base_url), "测试".into(), channel)
        .await
        .unwrap();
    assert_eq!(
        events.try_iter().collect::<Vec<_>>(),
        vec![json!({ "type": "error", "message": "The model returned no text." }),]
    );
    server.await.unwrap();
}

#[tokio::test]
async fn streaming_command_reports_terminal_failures_without_exposing_server_details() {
    let mut failed = response(Value::Null);
    failed["status"] = json!("failed");
    failed["error"] = json!({"code": "server_error", "message": "test-key-not-real"});
    let mut incomplete = response(Value::Null);
    incomplete["status"] = json!("incomplete");
    incomplete["incomplete_details"] = json!({"reason": "max_output_tokens"});
    for terminal in [
        json!({"type": "response.failed", "sequence_number": 2, "response": failed}),
        json!({"type": "response.incomplete", "sequence_number": 2, "response": incomplete}),
        json!({"type": "error", "sequence_number": 2, "code": "server_error", "message": "test-key-not-real"}),
        json!({"type": "response.refusal.delta", "sequence_number": 2, "item_id": "msg-test", "output_index": 0, "content_index": 0, "delta": "test-key-not-real"}),
    ] {
        let (base_url, server) =
            mock_stream(vec![chunk(json!("部分回复")), terminal, completed()]).await;
        let (channel, events) = channel();
        chat_stream(config(base_url), "测试".into(), channel)
            .await
            .unwrap();
        let events = events.try_iter().collect::<Vec<_>>();
        assert_eq!(events.len(), 2);
        assert_eq!(events[0], json!({"type": "delta", "content": "部分回复"}));
        assert_eq!(events[1]["type"], "error");
        assert!(!events[1].to_string().contains("test-key-not-real"));
        assert!(
            !events[1]["message"]
                .as_str()
                .unwrap()
                .contains("response format")
        );
        server.await.unwrap();
    }
}

#[tokio::test]
async fn streaming_command_rejects_a_stream_that_ends_before_completion() {
    let (base_url, server) = mock_stream(vec![chunk(json!("部分回复"))]).await;
    let (channel, events) = channel();
    chat_stream(config(base_url), "测试".into(), channel)
        .await
        .unwrap();
    let events = events.try_iter().collect::<Vec<_>>();
    assert_eq!(events.len(), 2);
    assert_eq!(events[0], json!({"type": "delta", "content": "部分回复"}));
    assert_eq!(events[1]["type"], "error");
    assert!(
        events[1]["message"]
            .as_str()
            .unwrap()
            .contains("before completion")
    );
    server.await.unwrap();
}
