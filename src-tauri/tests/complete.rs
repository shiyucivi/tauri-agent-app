use std::time::Duration;

use serde_json::{Value, json};
use tauri_agent_app_lib::{
    api_config::ApiConfig,
    commands::{ChatStreamEvent, chat_stream},
    llm::{complete::chat_complete, structured::chat_complete_structured},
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
        body.push_str(&format!("data: {chunk}\n\n"));
    }
    body.push_str("data: [DONE]\n\n");
    mock_response("200 OK", "text/event-stream", body).await
}

async fn mock_response(
    status: &str,
    content_type: &str,
    body: String,
) -> (String, JoinHandle<(String, Value)>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base_url = format!("http://{}/v1///", listener.local_addr().unwrap());
    let status = status.to_owned();
    let content_type = content_type.to_owned();
    let server = tokio::spawn(async move {
        timeout(Duration::from_secs(5), async move {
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
            (headers, request)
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
    json!({
        "id": "chatcmpl-test", "object": "chat.completion",
        "created": 0, "model": "test-model",
        "choices": [{
            "index": 0,
            "message": { "role": "assistant", "content": content },
            "finish_reason": "stop"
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
    assert!(headers.starts_with("POST /v1/chat/completions HTTP/1.1\r\n"));
    assert!(
        headers
            .to_ascii_lowercase()
            .contains("authorization: bearer test-key-not-real")
    );
    assert_eq!(request["model"], "test-model");
    assert_eq!(request["stream"], false);
    assert_eq!(
        request["messages"],
        json!([
            {"role": "system", "content": GAIA_PROMPT},
            {"role": "user", "content": "What is the capital of France?"}
        ])
    );
    let format = &request["response_format"];
    assert_eq!(format["type"], "json_schema");
    assert_eq!(format["json_schema"]["strict"], true);
    assert_eq!(
        format["json_schema"]["schema"]["additionalProperties"],
        false
    );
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
    truncated["choices"][0]["finish_reason"] = json!("length");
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
        (
            "200 OK",
            json!({"id":"empty", "object":"chat.completion", "created":0, "model":"test-model", "choices":[]}),
        ),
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
    filtered["choices"][0]["finish_reason"] = json!("content_filter");
    let mut refused = response(Value::Null);
    refused["choices"][0]["message"]["refusal"] = json!("Cannot answer this question");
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
async fn sdk_sends_one_non_streaming_user_message_and_returns_text() {
    let expected = " 模型回复\n保留原始格式。 ";
    let (base_url, server) = mock_api("200 OK", response(json!(expected))).await;
    let reply = chat_complete(config(base_url), " 你好 ").await.unwrap();
    assert_eq!(reply, expected);
    let (headers, request) = server.await.unwrap();
    assert!(headers.starts_with("POST /v1/chat/completions HTTP/1.1\r\n"));
    assert!(
        headers
            .to_ascii_lowercase()
            .contains("authorization: bearer test-key-not-real\r\n")
    );
    assert_eq!(request["model"], "test-model");
    assert_eq!(request["stream"], false);
    assert!(request.get("response_format").is_none());
    assert_eq!(
        request["messages"],
        json!([{ "role": "user", "content": "你好" }])
    );
}

#[tokio::test]
async fn completion_sends_the_frontend_system_prompt_before_the_user_message() {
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
    assert_eq!(
        request["messages"],
        json!([
            { "role": "system", "content": "请使用中文回答。\n保持简洁。" },
            { "role": "user", "content": "你好" }
        ])
    );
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
    let mut empty_choices = response(json!("unused"));
    empty_choices["choices"] = json!([]);
    for body in [empty_choices, response(Value::Null), response(json!("  "))] {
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
    assert_eq!(request["response_format"]["type"], "json_schema");
    assert_eq!(
        request["response_format"]["json_schema"]["name"],
        "action_plan"
    );
    assert_eq!(request["response_format"]["json_schema"]["strict"], true);
    assert_eq!(
        request["messages"],
        json!([
            { "role": "system", "content": "请生成清晰的行动计划。" },
            { "role": "user", "content": "你好" }
        ])
    );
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
        "id": "chatcmpl-test", "object": "chat.completion.chunk",
        "created": 0, "model": "test-model",
        "choices": [{ "index": 0, "delta": { "content": content }, "finish_reason": null }]
    })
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
        chunk(Value::Null),
        chunk(json!("你好")),
        chunk(json!("，世界")),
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
    let (_, request) = server.await.unwrap();
    assert_eq!(request["stream"], true);
    assert_eq!(
        request["messages"],
        json!([
            { "role": "system", "content": "请用中文简洁回答。" },
            { "role": "user", "content": "测试" }
        ])
    );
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
    let (base_url, server) = mock_stream(vec![]).await;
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
