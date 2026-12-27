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
    AgentRequest, ApiConfig, CancellationToken, ModelState, send_response_stream,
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

fn channel<T>() -> (tauri::ipc::Channel<T>, std::sync::mpsc::Receiver<Value>) {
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

fn agent_request(message: &str) -> AgentRequest {
    AgentRequest {
        model: "qwen3.8-max".into(),
        message: message.into(),
    }
}

#[tokio::test]
async fn desktop_summary_cache_is_scoped_to_the_session_and_model() {
    let summary = |text: &str| {
        (
            "200 OK".into(),
            "application/json".into(),
            response(json!(text)).to_string(),
        )
    };
    let answer = || {
        let event = json!({"type":"response.completed","sequence_number":1,"response":response(json!("好"))});
        (
            "200 OK".into(),
            "text/event-stream".into(),
            format!("data: {event}\n\n"),
        )
    };
    let (url, server) = fixtures::mock_responses(vec![
        summary("甲摘要"),
        answer(),
        answer(),
        summary("乙摘要"),
        answer(),
        summary("另一个模型"),
        answer(),
    ])
    .await;
    let mut state = ModelState::new(config(url));
    let endpoint = state.endpoint.as_mut().ok().unwrap();
    endpoint.adapter = endpoint
        .adapter
        .clone()
        .with_context(crate::context::ContextConfig {
            window_tokens: 3000,
            reserved_output_tokens: 200,
        });
    let a = state.sessions.create("main");
    let b = state.sessions.create("main");
    for (id, name) in [(a, "甲"), (b, "乙")] {
        for text in [name.repeat(1800), "近".repeat(1100)] {
            assert!(
                state
                    .sessions
                    .begin("main", id)
                    .unwrap()
                    .commit(text, "好".into())
            );
        }
    }
    for (id, model, calls) in [
        (a, "qwen3.8-max", 1),
        (a, "qwen3.8-max", 0),
        (b, "qwen3.8-max", 1),
        (a, "qwen3.8-flash", 1),
    ] {
        let (events, rx) = channel();
        let request = AgentRequest {
            model: model.into(),
            message: "追问".into(),
        };
        assert_eq!(
            state
                .run_agent("main", Some(id), request, events)
                .await
                .unwrap()
                .as_deref(),
            Some("好")
        );
        let event = rx
            .try_iter()
            .find(|event| event["type"] == "roundCompleted")
            .unwrap();
        assert_eq!(event["context"]["summaryUsage"]["requests"], calls);
        assert_eq!(event["context"]["summarizedExchanges"], 1);
    }
    let requests = server.await.unwrap();
    for (index, text) in [
        (1, "甲摘要"),
        (2, "甲摘要"),
        (4, "乙摘要"),
        (6, "另一个模型"),
    ] {
        assert!(
            requests[index].1["input"][0]["content"]
                .as_str()
                .unwrap()
                .contains(text)
        );
    }
    assert_eq!(requests[5].1["model"], "qwen3.8-flash");
    assert!(requests[0].1.get("tools").is_none());
    assert_eq!(
        state.sessions.begin("main", a).unwrap().history()[0].user,
        "甲".repeat(1800)
    );
}

#[tokio::test]
async fn sessions_replay_only_completed_exchanges_and_allow_model_changes() {
    let success = |text: &str| {
        let event = json!({"type":"response.completed","sequence_number":1,
            "response":response(json!(text))});
        (
            "200 OK".into(),
            "text/event-stream".into(),
            format!("data: {event}\n\n"),
        )
    };
    let (url, server) = fixtures::mock_responses(vec![
        success("上海"),
        (
            "200 OK".into(),
            "text/event-stream".into(),
            format!("data: {}\n\n", chunk(json!("未完成"))),
        ),
        success("独立回答"),
        success("你在上海"),
        success("上海"),
    ])
    .await;
    let state = ModelState::new(config(url));
    let first = state.sessions.create("main");
    let second = state.sessions.create("main");
    for (id, message, model, expected) in [
        (first, "  我在上海  ", "qwen3.8-max", Some("上海")),
        (first, "断流问题", "qwen3.8-max", None),
        (second, "独立问题", "qwen3.8-max", Some("独立回答")),
        (first, "我在哪", "qwen3.8-flash", Some("你在上海")),
        (first, "重复", "qwen3.8-flash", Some("上海")),
    ] {
        let (events, _receiver) = channel();
        let request = AgentRequest {
            message: message.into(),
            model: model.into(),
        };
        let answer = state
            .run_agent("main", Some(id), request, events)
            .await
            .unwrap();
        assert_eq!(answer.as_deref(), expected);
    }
    let requests = server.await.unwrap();
    let messages = |index: usize| {
        requests[index].1["input"]
            .as_array()
            .unwrap()
            .iter()
            .map(|item| json!([item["role"], item["content"]]))
            .collect::<Vec<_>>()
    };
    assert_eq!(messages(2), [json!(["user", "独立问题"])]);
    assert_eq!(requests[3].1["model"], "qwen3.8-flash");
    assert_eq!(requests[3].1["store"], false);
    assert_eq!(
        messages(3),
        [
            json!(["user", "我在上海"]),
            json!(["assistant", "上海"]),
            json!(["user", "我在哪"])
        ]
    );
    assert_eq!(
        messages(4),
        [
            json!(["user", "我在上海"]),
            json!(["assistant", "上海"]),
            json!(["user", "我在哪"]),
            json!(["assistant", "你在上海"]),
            json!(["user", "重复"])
        ]
    );
    assert!(state.sessions.delete("main", first));
    let (events, _receiver) = channel();
    assert!(
        state
            .run_agent("main", Some(first), agent_request("已删除"), events)
            .await
            .is_err()
    );
}

#[tokio::test]
async fn desktop_agent_streams_rounds_and_calculator_without_private_arguments() {
    let mut first = response(json!("先计算"));
    first["output"].as_array_mut().unwrap().push(json!({
        "type": "function_call", "id": "fc-test", "call_id": "call-test", "name": "calculator",
        "arguments": json!({"operator":"multiply","arg1":2,"arg2":3}).to_string()
    }));
    let sse = |events: Vec<Value>| {
        let mut body = String::new();
        for (i, mut event) in events.into_iter().enumerate() {
            event["sequence_number"] = json!(i + 1);
            body.push_str(&format!("data: {event}\n\n"));
        }
        ("200 OK".into(), "text/event-stream".into(), body)
    };
    let mut added = first["output"][1].clone();
    added["arguments"] = json!("");
    let preview = json!({"operator":"add","arg1":2,"arg2":3});
    let (url, server) = fixtures::mock_responses(vec![
        sse(vec![
            chunk(json!("先计算")),
            json!({"type":"response.output_item.added","output_index":1,"item":added}),
            json!({"type":"response.function_call_arguments.delta","output_index":1,
                   "item_id":"fc-test","delta":"private-fragment"}),
            json!({"type":"response.function_call_arguments.done","output_index":1,
                   "item_id":"fc-test","arguments":preview.to_string()}),
            json!({"type":"response.output_item.done","output_index":1,"item":first["output"][1]}),
            json!({"type":"response.completed","response":first}),
        ]),
        sse(vec![
            json!({"type":"response.completed","response":response(json!("6"))}),
        ]),
    ])
    .await;
    let state = ModelState::new(config(url));
    let (channel, events) = channel();
    let session = state.sessions.create("main");
    let answer = state
        .run_agent("main", Some(session), agent_request("2 * 3"), channel)
        .await
        .unwrap();
    assert_eq!(answer.as_deref(), Some("6"));
    let turn = state.sessions.begin("main", session).unwrap();
    assert_eq!(turn.history().len(), 1);
    assert_eq!(turn.history()[0].user, "2 * 3");
    assert_eq!(turn.history()[0].assistant, "6");
    assert!(state.active_streams.lock().unwrap().is_empty());
    let events = events.try_iter().collect::<Vec<_>>();
    let id = &events[0]["runId"];
    assert!(id.is_string());
    assert!(events.iter().all(|event| &event["runId"] == id));
    assert_eq!(
        events
            .iter()
            .map(|e| e["type"].as_str().unwrap())
            .collect::<Vec<_>>(),
        [
            "runStarted",
            "roundStarted",
            "textDelta",
            "toolCallGenerating",
            "toolCallReady",
            "roundCompleted",
            "toolCallStarted",
            "toolCallFinished",
            "roundStarted",
            "textDelta",
            "roundCompleted",
            "runCompleted"
        ]
    );
    assert!(events[3].get("arguments").is_none());
    assert_eq!(events[4]["arguments"], preview);
    assert_eq!(
        events[5]["usage"],
        json!({"inputTokens":57,"outputTokens":44,"totalTokens":101})
    );
    assert_eq!(events[5]["context"]["omittedExchanges"], 0);
    assert!(
        events[10]["context"]["estimatedInputTokens"]
            .as_u64()
            .unwrap()
            > events[5]["context"]["estimatedInputTokens"]
                .as_u64()
                .unwrap()
    );
    assert_eq!(
        events[6]["arguments"],
        json!({"operator":"multiply","arg1":2,"arg2":3})
    );
    assert_eq!(events[4]["callId"], events[6]["callId"]);
    assert!(!serde_json::to_string(&events).unwrap().contains("private"));
    assert_eq!(
        events[7],
        json!({"type":"toolCallFinished","runId":id,"round":1,
        "callId":"call-test","name":"calculator","success":true})
    );
    assert_eq!(events[9]["content"], "6");
    assert_eq!(events[11]["toolCalls"], 1);
    assert_eq!(events[11]["rounds"], 2);
    let requests = server.await.unwrap();
    let request = &requests[0].1;
    assert_eq!(request["model"], "qwen3.8-max");
    assert_eq!(request["tools"].as_array().unwrap().len(), 1);
    assert_eq!(request["tools"][0]["name"], "calculator");
}

#[tokio::test]
async fn desktop_agent_reports_failure_and_cleans_up_disconnected_channels() {
    let state = ModelState::new(config("http://127.0.0.1:1/v1".into()));
    let (events, receiver) = channel();
    assert_eq!(
        state
            .run_agent("main", None, agent_request(" "), events)
            .await
            .unwrap(),
        None
    );
    let messages = receiver.try_iter().collect::<Vec<_>>();
    assert_eq!(messages.len(), 2);
    assert_eq!(messages[1]["type"], "runFailed");
    assert_eq!(messages[1]["error"], "invalidRequest");
    let broken = tauri::ipc::Channel::new(|_| Err(std::io::Error::other("closed").into()));
    assert!(
        state
            .run_agent("main", None, agent_request("test"), broken)
            .await
            .is_err()
    );
    assert!(state.active_streams.lock().unwrap().is_empty());
}

#[tokio::test]
async fn desktop_agent_cancel_is_scoped_to_the_requesting_webview() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let state = ModelState::new(config(format!(
        "http://{}/v1",
        listener.local_addr().unwrap()
    )));
    let (events, receiver) = channel();
    let id = events.id();
    let session_id = state.sessions.create("main");
    let run = state.run_agent("main", Some(session_id), agent_request("test"), events);
    let cancel = async {
        let (_socket, _) = listener.accept().await.unwrap();
        state.cancel_stream("other", id);
        assert!(!state.active_streams.lock().unwrap()[&("main".into(), id)].is_cancelled());
        state.cancel_stream("main", id);
    };
    let (result, ()) = timeout(Duration::from_secs(5), async { tokio::join!(run, cancel) })
        .await
        .unwrap();
    assert_eq!(result.unwrap(), None);
    let events = receiver.try_iter().collect::<Vec<_>>();
    assert_eq!(events.len(), 3);
    assert_eq!(events[2]["type"], "runCancelled");
    assert!(
        state
            .sessions
            .begin("main", session_id)
            .unwrap()
            .history()
            .is_empty()
    );
    assert!(state.active_streams.lock().unwrap().is_empty());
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
        &client,
        &api,
        "qwen3.8-flash",
        "测试",
        channel,
        cancel.clone(),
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
