use futures::StreamExt;
use serde_json::{Value, json};
use std::time::Duration;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
    task::JoinHandle,
    time::timeout,
};

use super::{
    ApiConfig, CancellationToken, ModelState, ResponseStreamEvent, send_response_stream,
    validate_desktop_model,
};
use crate::llm::responses_stream::{ResponseStreamCancelled, response_stream};

#[path = "../../tests/support/responses.rs"]
mod fixtures;
use fixtures::{config, mock_api, mock_response, response};

#[test]
fn missing_model_configuration_is_reported_when_the_endpoint_is_requested() {
    let state = ModelState::new(ApiConfig {
        base_url: String::new(),
        api_key: String::new(),
        system_prompt: String::new(),
    });
    let error = state.endpoint().err().expect("empty config was accepted");
    assert!(
        error
            .0
            .as_str()
            .unwrap()
            .contains("model_constants.local.rs")
    );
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
    tauri::ipc::Channel<ResponseStreamEvent>,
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
    let client = api.create_client().unwrap();
    send_response_stream(
        &client,
        &api,
        "qwen3.8-max",
        " 测试 ",
        channel,
        CancellationToken::new(),
    )
    .await
    .unwrap();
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
    assert_eq!(request["model"], "qwen3.8-max");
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
    let api = config(base_url);
    let client = api.create_client().unwrap();
    let (channel, events) = channel();
    send_response_stream(
        &client,
        &api,
        "qwen3.8-flash",
        "测试",
        channel,
        CancellationToken::new(),
    )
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
    let api = config(base_url);
    let client = api.create_client().unwrap();
    let (channel, events) = channel();
    send_response_stream(
        &client,
        &api,
        "qwen3.8-flash",
        "测试",
        channel,
        CancellationToken::new(),
    )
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
    let api = config(base_url);
    let client = api.create_client().unwrap();
    let (channel, events) = channel();
    send_response_stream(
        &client,
        &api,
        "qwen3.8-flash",
        "测试",
        channel,
        CancellationToken::new(),
    )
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
        let api = config(base_url);
        let client = api.create_client().unwrap();
        let (channel, events) = channel();
        send_response_stream(
            &client,
            &api,
            "qwen3.8-flash",
            "测试",
            channel,
            CancellationToken::new(),
        )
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
    let api = config(base_url);
    let client = api.create_client().unwrap();
    let (channel, events) = channel();
    send_response_stream(
        &client,
        &api,
        "qwen3.8-flash",
        "测试",
        channel,
        CancellationToken::new(),
    )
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

#[tokio::test(start_paused = true)]
async fn slow_model_requests_keep_waiting_and_streaming_can_still_be_cancelled() {
    // Leave both requests without response headers, well past the old 120-second limit.
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let api = config(format!("http://{}/v1", listener.local_addr().unwrap()));
    let client = api.create_client().unwrap();
    let cancel = CancellationToken::new();
    let (channel, events) = channel();
    let text = crate::llm::responses::response_text(&client, &api, "qwen3.8-flash", "测试");
    let stream = send_response_stream(
        &client, &api, "qwen3.8-flash", "测试", channel, cancel.clone(),
    );
    futures::pin_mut!(text, stream);
    assert!(futures::poll!(&mut text).is_pending());
    assert!(futures::poll!(&mut stream).is_pending());
    tokio::time::advance(Duration::from_secs(600)).await;
    assert!(futures::poll!(&mut text).is_pending());
    assert!(futures::poll!(&mut stream).is_pending());
    cancel.cancel();
    stream.await.unwrap();
    assert_eq!(
        events.try_iter().collect::<Vec<_>>(),
        vec![json!({ "type": "cancelled" })],
    );
}

#[tokio::test]
async fn streaming_command_reports_cancellation_without_an_error() {
    let api = config("http://127.0.0.1:1/v1".into());
    let client = api.create_client().unwrap();
    let (channel, events) = channel();
    let cancel = CancellationToken::new();
    cancel.cancel();
    send_response_stream(&client, &api, "qwen3.8-flash", "测试", channel, cancel)
        .await
        .unwrap();
    assert_eq!(
        events.try_iter().collect::<Vec<_>>(),
        vec![json!({ "type": "cancelled" })],
    );
}

#[tokio::test]
async fn response_stream_can_be_cancelled_while_waiting_for_response_headers() {
    timeout(Duration::from_secs(5), async {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let api = config(format!("http://{}/v1", listener.local_addr().unwrap()));
        let client = api.create_client().unwrap();
        let cancel = CancellationToken::new();
        let request = response_stream(&client, &api, "qwen3.8-flash", "测试", cancel.clone());
        let (result, ()) = tokio::join!(request, async {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut request_byte = [0];
            socket.read_exact(&mut request_byte).await.unwrap();
            cancel.cancel();
            socket.read_to_end(&mut Vec::new()).await.unwrap();
        });
        let error = result.err().expect("request should be cancelled");
        assert!(error.is::<ResponseStreamCancelled>());
    })
    .await
    .expect("the request should have closed after cancellation");
}

#[tokio::test]
async fn response_stream_cancellation_closes_an_idle_upstream_after_partial_output() {
    timeout(Duration::from_secs(5), async {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let api = config(format!("http://{}/v1", listener.local_addr().unwrap()));
        let server = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut request_byte = [0];
            socket.read_exact(&mut request_byte).await.unwrap();
            let body = format!("data: {}\n\n", chunk(json!("部分回复")));
            // Advertise a longer body so the connection stays open after the first fragment.
            let headers = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\n\r\n",
                body.len() + 100,
            );
            socket.write_all(headers.as_bytes()).await.unwrap();
            socket.write_all(body.as_bytes()).await.unwrap();
            socket.read_to_end(&mut Vec::new()).await.unwrap();
        });

        let client = api.create_client().unwrap();
        let cancel = CancellationToken::new();
        let stream = response_stream(&client, &api, "qwen3.8-flash", "测试", cancel.clone())
            .await
            .unwrap();
        futures::pin_mut!(stream);
        assert_eq!(stream.next().await.unwrap().unwrap(), "部分回复");

        let (cancelled, ()) = tokio::join!(stream.next(), async { cancel.cancel() });
        assert!(
            cancelled
                .unwrap()
                .unwrap_err()
                .is::<ResponseStreamCancelled>()
        );
        server.await.unwrap();
        assert!(stream.next().await.is_none());
    })
    .await
    .expect("the upstream stream should have closed after cancellation");
}

#[test]
fn accepts_the_desktop_model_choices() {
    assert!(validate_desktop_model("qwen3.8-flash").is_ok());
    assert!(validate_desktop_model("qwen3.8-max").is_ok());
    assert!(validate_desktop_model("unknown-model").is_err());
}
