use serde_json::{Value, json};
use tokio::task::JoinHandle;

use super::{
    ApiConfig, ModelState, ResponseStreamEvent, send_response_stream, validate_desktop_model,
};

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
    send_response_stream(&client, &api, "qwen3.8-max", " 测试 ", channel)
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
    send_response_stream(&client, &api, "qwen3.8-flash", "测试", channel)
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
    send_response_stream(&client, &api, "qwen3.8-flash", "测试", channel)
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
    send_response_stream(&client, &api, "qwen3.8-flash", "测试", channel)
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
        send_response_stream(&client, &api, "qwen3.8-flash", "测试", channel)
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
    send_response_stream(&client, &api, "qwen3.8-flash", "测试", channel)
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

#[test]
fn accepts_the_desktop_model_choices() {
    assert!(validate_desktop_model("qwen3.8-flash").is_ok());
    assert!(validate_desktop_model("qwen3.8-max").is_ok());
    assert!(validate_desktop_model("unknown-model").is_err());
}
