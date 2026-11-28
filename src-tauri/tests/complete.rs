use std::time::Duration;

use serde_json::{Value, json};
use tauri_agent_app_lib::{
    api_config::ApiConfig,
    llm::{complete::chat_complete, structured::chat_complete_structured},
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
    task::JoinHandle,
    time::timeout,
};

async fn mock_api(status: &str, body: Value) -> (String, JoinHandle<(String, Value)>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base_url = format!("http://{}/v1///", listener.local_addr().unwrap());
    let status = status.to_owned();
    let body = body.to_string();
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
                "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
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

#[tokio::test]
async fn sdk_sends_one_non_streaming_user_message_and_returns_text() {
    let expected = " 模型回复\n保留原始格式。 ";
    let (base_url, server) = mock_api("200 OK", response(json!(expected))).await;
    let reply = chat_complete(config(base_url), " 你好 ".into())
        .await
        .unwrap();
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
async fn supports_keyless_local_services() {
    let (base_url, server) = mock_api("200 OK", response(json!("本地回复"))).await;
    let mut api = config(base_url);
    api.api_key.clear();
    assert_eq!(chat_complete(api, "你好".into()).await.unwrap(), "本地回复");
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
    let error = chat_complete(config(base_url), "你好".into())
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
    let error = chat_complete(config(base_url), "你好".into())
        .await
        .unwrap_err()
        .to_string();
    assert!(error.contains("响应格式"));
    assert!(!error.contains("test-key-not-real"));
    server.await.unwrap();
}

#[tokio::test]
async fn rejects_responses_without_text() {
    let mut empty_choices = response(json!("unused"));
    empty_choices["choices"] = json!([]);
    for body in [empty_choices, response(Value::Null), response(json!("  "))] {
        let (base_url, server) = mock_api("200 OK", body).await;
        let error = chat_complete(config(base_url), "你好".into())
            .await
            .unwrap_err()
            .to_string();
        assert_eq!(error, "模型未返回文字内容。");
        server.await.unwrap();
    }
}

#[tokio::test]
async fn validates_message_and_config_before_sending() {
    let error = chat_complete(config("http://127.0.0.1:1/v1".into()), " \n ".into())
        .await
        .unwrap_err()
        .to_string();
    assert_eq!(error, "消息不能为空。");
    let error = chat_complete(config("ftp://example.com/v1".into()), "你好".into())
        .await
        .unwrap_err()
        .to_string();
    assert!(error.contains("API 地址"));
}

#[tokio::test]
async fn structured_completion_still_returns_an_action_plan() {
    let expected = action_plan("测试目标");
    let (base_url, server) = mock_api("200 OK", response(json!(expected.to_string()))).await;
    let plan = chat_complete_structured(config(base_url), "你好".into())
        .await
        .unwrap();
    assert_eq!(serde_json::to_value(plan).unwrap(), expected);
    let (_, request) = server.await.unwrap();
    assert_eq!(request["response_format"]["type"], "json_schema");
    assert_eq!(
        request["response_format"]["json_schema"]["name"],
        "action_plan"
    );
    assert_eq!(request["response_format"]["json_schema"]["strict"], true);
}

#[tokio::test]
async fn rejects_invalid_action_plans_and_preserves_the_parse_error() {
    for content in ["not-json", r#"{"goal":"缺少必填字段"}"#] {
        let (base_url, server) = mock_api("200 OK", response(json!(content))).await;
        let error = chat_complete_structured(config(base_url), "你好".into())
            .await
            .unwrap_err();
        assert_eq!(error.to_string(), "无法解析模型返回的行动计划。");
        assert!(error.downcast_ref::<serde_json::Error>().is_some());
        server.await.unwrap();
    }
}
