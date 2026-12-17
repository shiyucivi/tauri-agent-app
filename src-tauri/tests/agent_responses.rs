use serde_json::{Value, json};
use std::sync::Arc;
use tauri_agent_app_lib::{
    agent::{
        AgentConfig, AgentError, AgentRequest, AgentRuntime, ResponsesAdapter, TracingEventSink,
    },
    api_config::ApiConfig,
    llm::responses_react::responses_react_with_tools,
    tools::{
        ToolRegistry,
        calculator::Calculator,
        filesystem::{TextReader, TextWriter},
    },
};
use tokio_util::sync::CancellationToken;

#[path = "support/responses.rs"]
mod fixtures;
use fixtures::{config, mock_api, mock_responses, response};

fn runtime(base_url: String, tools: ToolRegistry) -> AgentRuntime {
    let mut api = config(base_url);
    api.system_prompt = "Answer in Chinese".into();
    let adapter = ResponsesAdapter::new(api.create_client().unwrap(), api);
    AgentRuntime::new(Arc::new(adapter), tools, AgentConfig::default())
}

fn request(message: &str) -> AgentRequest {
    AgentRequest {
        model: "test-model".into(),
        message: message.into(),
    }
}

fn ok(body: Value) -> (String, String, String) {
    ("200 OK".into(), "application/json".into(), body.to_string())
}

fn call(id: &str, name: &str, args: Value) -> Value {
    json!({
        "type": "function_call", "id": format!("fc-{id}"),
        "call_id": id, "name": name, "arguments": args.to_string()
    })
}

fn tool_result(item: &Value, id: &str) -> Value {
    assert_eq!(item["type"], "function_call_output");
    assert_eq!(item["call_id"], id);
    serde_json::from_str(item["output"].as_str().unwrap()).unwrap()
}

#[tokio::test]
async fn replays_complete_outputs_pairs_calls_and_starts_fresh_on_reuse() {
    let mut first = response(json!("Working"));
    // Responses serializes this optional output-text field even when absent.
    first["output"][0]["content"][0]["logprobs"] = Value::Null;
    let items = first["output"].as_array_mut().unwrap();
    items.insert(
        0,
        json!({"type":"reasoning","id":"r1","summary":[],"encrypted_content":"ciphertext"}),
    );
    items.push(call(
        "a",
        "calculator",
        json!({"operator":"multiply","arg1":2,"arg2":3}),
    ));
    items.push(call("b", "unregistered", json!({})));
    let (url, server) = mock_responses(vec![
        ok(first.clone()),
        ok(response(json!("6"))),
        ok(response(json!("Hi"))),
    ])
    .await;
    let mut tools = ToolRegistry::new();
    tools.register(Calculator).unwrap();
    let runtime = runtime(url, tools);
    let result = runtime
        .run(
            request("calculate"),
            CancellationToken::new(),
            &TracingEventSink,
        )
        .await
        .unwrap();
    assert_eq!(result.answer, "6");
    assert_eq!((result.rounds, result.tool_calls), (2, 2));
    let second = runtime
        .run(
            request("hello"),
            CancellationToken::new(),
            &TracingEventSink,
        )
        .await
        .unwrap();
    assert_ne!(result.run_id, second.run_id);
    assert_eq!((second.rounds, second.tool_calls), (1, 0));
    let requests = server.await.unwrap();
    for (_, req) in &requests {
        assert_eq!(req["model"], "test-model");
        assert_eq!(req["instructions"], "Answer in Chinese");
        assert_eq!(req["store"], false);
        assert_eq!(req["stream"], false);
        assert_eq!(req["include"], json!(["reasoning.encrypted_content"]));
        assert_eq!(req["tools"][0]["name"], "calculator");
        assert!(req.get("previous_response_id").is_none());
    }
    let input = requests[1].1["input"].as_array().unwrap();
    assert_eq!(input.len(), 7);
    assert_eq!(&input[1..5], first["output"].as_array().unwrap());
    assert_eq!(tool_result(&input[5], "a")["data"], 6.0);
    assert_eq!(tool_result(&input[6], "b")["success"], false);
    let fresh = &requests[2].1["input"];
    assert_eq!(fresh.as_array().unwrap().len(), 1);
    assert_eq!(fresh[0]["content"], "hello");
}

#[tokio::test]
async fn react_only_executes_registered_tools_with_authorized_aliases() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("input.txt");
    std::fs::write(&source, "hello").unwrap();
    let mut tools = ToolRegistry::new();
    tools.register(TextReader::new(&source)).unwrap();

    let mut first = response(Value::Null);
    first["output"] = json!([
        call("denied", "text_reader", json!({"path": source})),
        call(
            "missing",
            "text_writer",
            json!({"path":"result.txt","content":"x"})
        ),
        call("allowed", "text_reader", json!({"path":"source.txt"})),
    ]);
    let (url, server) = mock_responses(vec![ok(first), ok(response(json!("Done")))]).await;
    let api = config(url);
    let client = api.create_client().unwrap();
    responses_react_with_tools(&client, &api, "test-model", "read", &tools)
        .await
        .unwrap();

    let requests = server.await.unwrap();
    let tools = requests[0].1["tools"].as_array().unwrap();
    assert_eq!(tools.len(), 1);
    assert_eq!(tools[0]["name"], "text_reader");
    let input = &requests[1].1["input"];
    assert_eq!(tool_result(&input[4], "denied")["success"], false);
    assert_eq!(tool_result(&input[5], "missing")["success"], false);
    assert_eq!(
        tool_result(&input[6], "allowed")["data"]["content"],
        "hello"
    );
}

#[tokio::test]
async fn translation_replays_the_read_then_writes_only_to_the_authorized_file() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("private-input");
    let destination = dir.path().join("private-output");
    std::fs::write(&source, "Hello").unwrap();
    let mut tools = ToolRegistry::new();
    tools.register(TextReader::new(&source)).unwrap();
    tools.register(TextWriter::new(&destination)).unwrap();
    let mut read = response(Value::Null);
    read["output"] = json!([call("read", "text_reader", json!({"path":"source.txt"}))]);
    let mut write = response(Value::Null);
    write["output"] = json!([call(
        "write",
        "text_writer",
        json!({"path":"result.txt","content":"你好"})
    )]);
    let (url, server) =
        mock_responses(vec![ok(read), ok(write), ok(response(json!("完成")))]).await;
    let result = runtime(url, tools)
        .run(
            request("translate"),
            CancellationToken::new(),
            &TracingEventSink,
        )
        .await
        .unwrap();
    assert_eq!((result.rounds, result.tool_calls), (3, 2));
    assert_eq!(std::fs::read_to_string(destination).unwrap(), "你好");
    let requests = server.await.unwrap();
    for (_, req) in &requests {
        let body = req.to_string();
        assert!(!body.contains("private-input") && !body.contains("private-output"));
    }
    let input = &requests[2].1["input"];
    assert_eq!(input[2], requests[1].1["input"][2]);
    assert_eq!(tool_result(&input[2], "read")["data"]["content"], "Hello");
    assert_eq!(
        tool_result(&input[4], "write")["data"],
        json!({"path":"result.txt", "bytes":6})
    );
}

#[tokio::test]
async fn refuses_incomplete_or_failed_responses_without_executing_calls() {
    let mut refusal = response(Value::Null);
    refusal["output"][0]["content"] = json!([{"type":"refusal", "refusal":"declined"}]);
    let mut incomplete = response(json!("partial"));
    incomplete["status"] = json!("incomplete");
    for (status, body, expected) in [
        ("200 OK", refusal, AgentError::Refused),
        ("200 OK", incomplete, AgentError::Incomplete),
        (
            "400 Bad Request",
            json!({"error":{"message":"bad request","type":"invalid_request_error"}}),
            AgentError::ModelRequest,
        ),
    ] {
        let (url, server) = mock_api(status, body).await;
        let result = runtime(url, ToolRegistry::new())
            .run(
                request("hello"),
                CancellationToken::new(),
                &TracingEventSink,
            )
            .await;
        assert_eq!(result.unwrap_err(), expected);
        server.await.unwrap();
    }
}
