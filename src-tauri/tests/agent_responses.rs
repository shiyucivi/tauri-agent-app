use serde_json::{Value, json};
use std::sync::{Arc, Mutex};
use tauri_agent_app_lib::{
    agent::{
        AgentConfig, AgentError, AgentEvent, AgentEventSink, AgentModel, AgentRequest,
        AgentRuntime, ModelEvent, ModelEventSink, ResponsesAdapter, TracingEventSink,
    },
    api_config::ApiConfig,
    context::{ContextConfig, TokenUsage},
    llm::responses_react::responses_react_with_tools,
    session::Exchange,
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

#[derive(Default)]
struct Events(Mutex<Vec<AgentEvent>>);

impl AgentEventSink for Events {
    fn emit(&self, event: AgentEvent) {
        self.0.lock().unwrap().push(event);
    }
}

fn sse(events: Vec<Value>) -> (String, String, String) {
    let mut body = String::new();
    for (index, mut event) in events.into_iter().enumerate() {
        event["sequence_number"] = json!(index + 1);
        body.push_str(&format!("data: {event}\n\n"));
    }
    ("200 OK".into(), "text/event-stream".into(), body)
}

fn delta(text: &str) -> Value {
    json!({
        "type": "response.output_text.delta", "output_index": 0,
        "content_index": 0, "item_id": "msg-test", "delta": text
    })
}

fn completed(body: Value) -> Value {
    json!({"type":"response.completed", "response":body})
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
        sse(vec![
            delta("Work"),
            delta("ing"),
            json!({"type":"response.function_call_arguments.delta", "output_index":2,
                   "item_id":"fc-a", "delta":"{partial"}),
            completed(first.clone()),
        ]),
        sse(vec![delta("6"), completed(response(json!("6")))]),
        sse(vec![completed(response(json!("Hi")))]),
    ])
    .await;
    let mut tools = ToolRegistry::new();
    tools.register(Calculator).unwrap();
    let runtime = runtime(url, tools);
    let events = Events::default();
    let result = runtime
        .run(request("calculate"), CancellationToken::new(), &events)
        .await
        .unwrap();
    assert_eq!(result.answer, "6");
    assert_eq!((result.rounds, result.tool_calls), (2, 2));
    assert_eq!(result.reported_rounds, 2);
    assert_eq!(
        result.usage,
        Some(TokenUsage {
            input_tokens: 114,
            output_tokens: 88,
            total_tokens: 202
        })
    );
    use AgentEvent::*;
    let events = events.0.into_inner().unwrap();
    assert!(
        matches!(events.as_slice(), [
        RunStarted { .. }, RoundStarted { round: 1, .. },
        TextDelta { run_id, round: 1, content: a },
        TextDelta { round: 1, content: b, .. },
        RoundCompleted { round: 1, tool_calls: 2, .. },
        ToolCallStarted { .. }, ToolCallFinished { success: true, .. },
        ToolCallStarted { .. }, ToolCallFinished { success: false, .. },
        RoundStarted { round: 2, .. },
        TextDelta { round: 2, content: answer, .. },
        RoundCompleted { round: 2, tool_calls: 0, .. },
        RunCompleted { .. },
    ] if *run_id == result.run_id && a == "Work" && b == "ing" && answer == "6"),
        "{events:?}"
    );
    let events = Events::default();
    let second = runtime
        .run(request("hello"), CancellationToken::new(), &events)
        .await
        .unwrap();
    assert_ne!(result.run_id, second.run_id);
    let events = events.0.into_inner().unwrap();
    assert!(matches!(&events[2], TextDelta {run_id, round: 1, content}
        if *run_id == second.run_id && content == "Hi"));
    assert_eq!((second.rounds, second.tool_calls), (1, 0));
    assert_eq!(second.usage.unwrap().total_tokens, 101);
    let requests = server.await.unwrap();
    for (_, req) in &requests {
        assert_eq!(req["model"], "test-model");
        assert_eq!(req["instructions"], "Answer in Chinese");
        assert_eq!(req["store"], false);
        assert_eq!(req["stream"], true);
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
async fn prunes_history_again_after_tools_and_reports_only_known_usage() {
    let mut first = response(json!("计算".repeat(160)));
    first["output"]
        .as_array_mut()
        .unwrap()
        .push(call("a", "unknown", json!({})));
    let mut second = response(json!("ok"));
    second["usage"] = Value::Null;
    let (url, server) = mock_responses(vec![
        ok(response(json!("青竹阶段摘要"))),
        ok(response(json!("项目代号青竹"))),
        sse(vec![completed(first)]),
        ok(response(json!("项目代号青竹，结果是 56"))),
        sse(vec![completed(second)]),
    ])
    .await;
    let config = config(url);
    let adapter = ResponsesAdapter::new(config.create_client().unwrap(), config).with_context(
        ContextConfig {
            window_tokens: 1600,
            reserved_output_tokens: 200,
        },
    );
    let agent = AgentRuntime::new(
        Arc::new(adapter),
        ToolRegistry::new(),
        AgentConfig::default(),
    );
    let history = [
        format!("项目代号青竹。{}", "旧".repeat(2000)),
        format!("结果是 56。{}", "中".repeat(1100)),
        "最近".into(),
    ]
    .map(|user| Exchange {
        user,
        assistant: "好".into(),
    });
    let events = Events::default();
    let result = agent
        .run_with_history(request("追问"), &history, CancellationToken::new(), &events)
        .await
        .unwrap();
    assert_eq!(result.reported_rounds, 1);
    assert_eq!(result.usage.unwrap().total_tokens, 101);
    assert_eq!(result.summary_usage.requests, 3);
    assert_eq!(result.summary_usage.reported, 3);
    assert_eq!(result.summary_usage.tokens.total_tokens, 303);
    let events = events.0.into_inner().unwrap();
    assert!(!serde_json::to_string(&events).unwrap().contains("青竹"));
    let rounds = events
        .iter()
        .filter_map(|event| match event {
            AgentEvent::RoundCompleted {
                context: Some(context),
                usage,
                ..
            } => {
                assert_eq!(context.input_budget, 1400);
                assert!(context.estimated_input_tokens <= context.input_budget);
                assert_eq!(context.summarized_exchanges, context.omitted_exchanges);
                assert!((1..=175).contains(&context.summary_tokens));
                Some((context.omitted_exchanges, usage.is_some()))
            }
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(rounds, [(1, true), (2, false)]);
    let requests = server.await.unwrap();
    for index in [0, 1, 3] {
        let req = &requests[index].1;
        assert_eq!(req["model"], "test-model");
        assert_eq!(req["stream"], false);
        assert_eq!(req["store"], false);
        assert!(req.get("tools").is_none());
        assert!(req["max_output_tokens"].as_u64().unwrap() <= 175);
        let source = req["input"].as_str().unwrap();
        assert!(
            !source.contains("最近") && !source.contains("追问") && !source.contains("unknown")
        );
        assert!(
            tauri_agent_app_lib::context::estimate_tokens(source)
                + tauri_agent_app_lib::context::estimate_tokens(
                    req["instructions"].as_str().unwrap()
                )
                + 12
                <= 1400
        );
    }
    assert!(
        requests[1].1["input"]
            .as_str()
            .unwrap()
            .contains("青竹阶段摘要")
    );
    let update = requests[3].1["input"].as_str().unwrap();
    assert!(
        update.contains("项目代号青竹") && update.contains("结果是 56") && !update.contains("旧旧")
    );
    let first = &requests[2].1["input"];
    assert_eq!(first.as_array().unwrap().len(), 6);
    assert_eq!(first[0]["role"], "assistant");
    let summary = first[0]["content"].as_str().unwrap();
    assert!(summary.contains("项目代号青竹"));
    assert!(!summary.contains("56"));
    assert_eq!(first[1]["content"], history[1].user);
    let second = &requests[4].1["input"];
    assert_eq!(second.as_array().unwrap().len(), 7);
    let summary = second[0]["content"].as_str().unwrap();
    assert_eq!(summary.matches("青竹").count(), 1);
    assert!(summary.contains("结果是 56"));
    assert_eq!(second[1]["content"], "最近");
    assert_eq!(second[2]["content"], "好");
    assert_eq!(second[3]["content"], "追问");
    assert_eq!(second[5]["call_id"], "a");
    assert_eq!(tool_result(&second[6], "a")["success"], false);
}

#[tokio::test]
async fn broken_summaries_fall_back_without_changing_recent_messages_or_dispatching_tools() {
    let mut refusal = response(json!("ignored"));
    refusal["output"][0]["content"] = json!([{"type":"refusal","refusal":"declined"}]);
    let mut unexpected = response(json!("bad"));
    unexpected["output"]
        .as_array_mut()
        .unwrap()
        .push(call("x", "calculator", json!({})));
    for failure in [
        ok(refusal),
        ok(unexpected),
        ok(response(json!(""))),
        ok(response(json!("长".repeat(500)))),
        (
            "400 Bad Request".into(),
            "application/json".into(),
            "{}".into(),
        ),
    ] {
        let (url, server) =
            mock_responses(vec![failure, sse(vec![completed(response(json!("ok")))])]).await;
        let api = config(url);
        let adapter =
            ResponsesAdapter::new(api.create_client().unwrap(), api).with_context(ContextConfig {
                window_tokens: 1600,
                reserved_output_tokens: 200,
            });
        let history = ["过".repeat(1000), "近".repeat(600)].map(|user| Exchange {
            user,
            assistant: "好".into(),
        });
        let agent = AgentRuntime::new(
            Arc::new(adapter),
            ToolRegistry::new(),
            AgentConfig::default(),
        );
        let result = agent
            .run_with_history(
                request("追问"),
                &history,
                CancellationToken::new(),
                &TracingEventSink,
            )
            .await
            .unwrap();
        assert_eq!(result.summary_usage.requests, 1);
        assert_eq!(result.tool_calls, 0);
        assert_eq!(result.answer, "ok");
        let requests = server.await.unwrap();
        let input = &requests[1].1["input"];
        assert_eq!(input.as_array().unwrap().len(), 3);
        assert_eq!(input[0]["content"], history[1].user);
    }
}

#[tokio::test]
async fn required_input_over_budget_fails_before_sending_a_request() {
    let api = config("http://127.0.0.1:1".into());
    let adapter =
        ResponsesAdapter::new(api.create_client().unwrap(), api).with_context(ContextConfig {
            window_tokens: 100,
            reserved_output_tokens: 50,
        });
    let mut tools = ToolRegistry::new();
    assert!(adapter.start(&request("hi"), &tools, &[]).is_ok());
    assert!(matches!(
        adapter.start(&request(&"长".repeat(100)), &tools, &[]),
        Err(AgentError::ContextExceeded)
    ));
    tools.register(Calculator).unwrap();
    assert!(matches!(
        adapter.start(&request("hi"), &tools, &[]),
        Err(AgentError::ContextExceeded)
    ));
}

#[tokio::test]
async fn interleaved_previews_track_call_ids_and_only_completed_calls_enter_the_turn() {
    #[derive(Default)]
    struct PreviewEvents(Mutex<Vec<ModelEvent>>);
    impl ModelEventSink for PreviewEvents {
        fn emit(&self, event: ModelEvent) {
            self.0.lock().unwrap().push(event);
        }
    }
    let added = |index: u32, id: &str| {
        let mut item = call(id, "calculator", json!({}));
        item["arguments"] = json!("");
        json!({"type":"response.output_item.added","output_index":index,"item":item})
    };
    let (url, server) = mock_responses(vec![sse(vec![
        added(0, "a"),
        added(1, "b"),
        json!({"type":"response.function_call_arguments.delta","output_index":1,"item_id":"fc-b","delta":"B"}),
        json!({"type":"response.function_call_arguments.delta","output_index":0,"item_id":"fc-a","delta":"A"}),
        json!({"type":"response.function_call_arguments.done","output_index":1,"item_id":"fc-b","arguments":"{}"}),
        json!({"type":"response.output_item.done","output_index":1,"item":call("b","calculator",json!({}))}),
        json!({"type":"response.output_item.done","output_index":0,"item":call("a","calculator",json!({}))}),
        completed(response(json!("final"))),
    ])]).await;
    let api = config(url);
    let adapter = ResponsesAdapter::new(api.create_client().unwrap(), api);
    let mut tools = ToolRegistry::new();
    tools.register(Calculator).unwrap();
    let mut model = adapter.start(&request("preview"), &tools, &[]).unwrap();
    let events = PreviewEvents::default();
    let turn = model.next(vec![], &events).await.unwrap();
    assert!(turn.tool_calls.is_empty());
    use ModelEvent::*;
    assert!(matches!(events.0.into_inner().unwrap().as_slice(), [
        ToolCallStarted {call_id: first, ..}, ToolCallStarted {call_id: second, ..},
        ToolCallArgumentsDelta {call_id: b, delta: db}, ToolCallArgumentsDelta {call_id: a, delta: da},
        ToolCallReady {call: rb}, ToolCallReady {call: ra}, TextDelta {..}
    ] if first == "a" && second == "b" && b == "b" && db == "B" && a == "a" && da == "A"
        && rb.call_id == "b" && ra.call_id == "a"));
    server.await.unwrap();
}

#[tokio::test]
async fn disconnect_after_a_tool_item_never_dispatches_the_write() {
    let dir = tempfile::tempdir().unwrap();
    let destination = dir.path().join("must-not-exist");
    let mut tools = ToolRegistry::new();
    tools.register(TextWriter::new(&destination)).unwrap();
    let item = call(
        "write",
        "text_writer",
        json!({"path":"result.txt", "content":"private"}),
    );
    let (url, server) = mock_responses(vec![sse(vec![
        delta("准备写入"),
        json!({"type":"response.output_item.done", "output_index":1, "item":item}),
    ])])
    .await;
    let events = Events::default();
    let result = runtime(url, tools)
        .run(request("write"), CancellationToken::new(), &events)
        .await;
    assert_eq!(result.unwrap_err(), AgentError::StreamInterrupted);
    assert!(!destination.exists());
    assert!(matches!(
        events.0.into_inner().unwrap().as_slice(),
        [
            AgentEvent::RunStarted { .. },
            AgentEvent::RoundStarted { .. },
            AgentEvent::TextDelta { .. },
            AgentEvent::ToolCallReady { call_id, name, .. },
            AgentEvent::RunFailed {
                error: AgentError::StreamInterrupted,
                ..
            }
        ] if call_id == "write" && name == "text_writer"
    ));
    server.await.unwrap();
}

#[tokio::test]
async fn stopping_during_summarization_drops_the_request_without_starting_chat() {
    use tokio::{io::AsyncReadExt, net::TcpListener};
    tokio::time::timeout(std::time::Duration::from_secs(5), async {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let api = config(format!("http://{}/v1", listener.local_addr().unwrap()));
        let adapter =
            ResponsesAdapter::new(api.create_client().unwrap(), api).with_context(ContextConfig {
                window_tokens: 1600,
                reserved_output_tokens: 200,
            });
        let agent = AgentRuntime::new(
            Arc::new(adapter),
            ToolRegistry::new(),
            AgentConfig::default(),
        );
        let cancel = CancellationToken::new();
        let events = Events::default();
        let history = [Exchange {
            user: "历史".repeat(800),
            assistant: "好".into(),
        }];
        let server = async {
            let (mut socket, _) = listener.accept().await.unwrap();
            socket.read_exact(&mut [0u8; 1]).await.unwrap();
            cancel.cancel();
            let mut data = Vec::new();
            socket.read_to_end(&mut data).await.unwrap();
            assert!(String::from_utf8_lossy(&data).contains("\"stream\":false"));
        };
        let (result, ()) = tokio::join!(
            agent.run_with_history(request("追问"), &history, cancel.clone(), &events),
            server,
        );
        assert_eq!(result.unwrap_err(), AgentError::Cancelled);
        assert!(matches!(
            events.0.into_inner().unwrap().as_slice(),
            [
                AgentEvent::RunStarted { .. },
                AgentEvent::RoundStarted { .. },
                AgentEvent::RunCancelled { .. }
            ]
        ));
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn first_delta_arrives_before_completion_and_cancellation_closes_the_connection() {
    use tokio::{
        io::{AsyncReadExt, AsyncWriteExt},
        net::TcpListener,
    };
    struct CancelOnText {
        token: CancellationToken,
        events: Events,
    }
    impl AgentEventSink for CancelOnText {
        fn emit(&self, event: AgentEvent) {
            if matches!(event, AgentEvent::TextDelta { .. }) {
                self.token.cancel();
            }
            self.events.emit(event);
        }
    }

    // Only the test has a watchdog. The server never sends response.completed.
    tokio::time::timeout(std::time::Duration::from_secs(5), async {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/v1", listener.local_addr().unwrap());
        let server = async {
            let (mut socket, _) = listener.accept().await.unwrap();
            socket.read_exact(&mut [0u8; 1]).await.unwrap();
            let (_, _, body) = sse(vec![delta("首段")]);
            let headers = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\n\r\n",
                body.len() + 100,
            );
            socket.write_all(headers.as_bytes()).await.unwrap();
            socket.write_all(body.as_bytes()).await.unwrap();
            socket.read_to_end(&mut Vec::new()).await.unwrap();
        };
        let sink = CancelOnText {
            token: CancellationToken::new(),
            events: Events::default(),
        };
        let runtime = runtime(url, ToolRegistry::new());
        let run = runtime.run(request("hello"), sink.token.clone(), &sink);
        let (result, ()) = tokio::join!(run, server);
        assert_eq!(result.unwrap_err(), AgentError::Cancelled);
        assert!(matches!(sink.events.0.into_inner().unwrap().as_slice(), [
            AgentEvent::RunStarted { .. }, AgentEvent::RoundStarted { .. },
            AgentEvent::TextDelta { content, .. }, AgentEvent::RunCancelled { .. }
        ] if content == "首段"));
    })
    .await
    .expect("the first delta should trigger cancellation and close the idle server connection");
}

#[tokio::test]
async fn preserves_whitespace_and_never_repeats_the_final_text() {
    for last in [Value::Null, json!("你好 世界"), json!("你好 世界！")] {
        let expected = last.as_str().unwrap_or("你好 世界");
        let (url, server) = mock_responses(vec![sse(vec![
            delta("你好"),
            delta(""),
            delta(" "),
            delta("世界"),
            completed(response(last.clone())),
        ])])
        .await;
        let events = Events::default();
        let result = runtime(url, ToolRegistry::new())
            .run(request("hello"), CancellationToken::new(), &events)
            .await
            .unwrap();
        assert_eq!(result.answer, expected);
        let text: String = events
            .0
            .into_inner()
            .unwrap()
            .into_iter()
            .filter_map(|e| match e {
                AgentEvent::TextDelta { content, .. } => {
                    assert!(!content.is_empty());
                    Some(content)
                }
                _ => None,
            })
            .collect();
        assert_eq!(text, expected);
        server.await.unwrap();
    }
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
    let (url, server) = mock_responses(vec![
        sse(vec![completed(read)]),
        sse(vec![completed(write)]),
        sse(vec![
            delta("完"),
            delta("成"),
            completed(response(json!("完成"))),
        ]),
    ])
    .await;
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
    let mut failed = response(Value::Null);
    failed["status"] = json!("failed");
    for (terminal, expected) in [
        (completed(refusal), AgentError::Refused),
        (completed(incomplete.clone()), AgentError::Incomplete),
        (
            json!({"type":"response.incomplete","response":incomplete}),
            AgentError::Incomplete,
        ),
        (
            json!({"type":"response.failed","response":failed}),
            AgentError::ModelRequest,
        ),
        (
            json!({"type":"error","code":"server_error","message":"private"}),
            AgentError::ModelRequest,
        ),
        (
            json!({"type":"response.refusal.delta","item_id":"msg-test","output_index":0,"content_index":0,"delta":"private"}),
            AgentError::Refused,
        ),
        (
            json!({"type":"response.output_text.delta"}),
            AgentError::Protocol,
        ),
    ] {
        let (url, server) = mock_responses(vec![sse(vec![delta("部分"), terminal])]).await;
        let events = Events::default();
        let result = runtime(url, ToolRegistry::new())
            .run(request("hello"), CancellationToken::new(), &events)
            .await;
        assert_eq!(result.unwrap_err(), expected);
        let events = events.0.into_inner().unwrap();
        assert!(matches!(events.as_slice(), [
            AgentEvent::RunStarted { .. }, AgentEvent::RoundStarted { .. },
            AgentEvent::TextDelta { .. }, AgentEvent::RunFailed { error, .. }
        ] if *error == expected));
        server.await.unwrap();
    }

    let (url, server) = mock_api(
        "400 Bad Request",
        json!({"error":{"message":"bad request","type":"invalid_request_error"}}),
    )
    .await;
    let result = runtime(url, ToolRegistry::new())
        .run(
            request("hello"),
            CancellationToken::new(),
            &TracingEventSink,
        )
        .await;
    assert_eq!(result.unwrap_err(), AgentError::ModelRequest);
    server.await.unwrap();
}
