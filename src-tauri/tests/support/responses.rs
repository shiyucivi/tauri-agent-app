use std::time::Duration;

use serde_json::{Value, json};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
    task::JoinHandle,
    time::timeout,
};

use super::ApiConfig;

pub(super) async fn mock_api(status: &str, body: Value) -> (String, JoinHandle<(String, Value)>) {
    mock_response(status, "application/json", body.to_string()).await
}

pub(super) async fn mock_response(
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

pub(super) async fn mock_responses(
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
                .map_or(0, |(_, value)| value.trim().parse().unwrap());
            while bytes.len() < header_end + length {
                let count = stream.read(&mut buffer).await.unwrap();
                assert!(count > 0, "request ended before body");
                bytes.extend_from_slice(&buffer[..count]);
            }
            let request = if length == 0 { Value::Null } else {
                serde_json::from_slice(&bytes[header_end..header_end + length]).unwrap()
            };
            let body = match request.get("runId").and_then(Value::as_str) {
                Some(id) => body.replace("$RUN_ID", id),
                None => body,
            };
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

pub(super) fn config(base_url: String) -> ApiConfig {
    ApiConfig {
        base_url,
        api_key: "test-key-not-real".into(),
        system_prompt: String::new(),
    }
}

pub(super) fn response(content: Value) -> Value {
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
