use super::{
    ModelState, agent_request, attach_history, channel, chunk,
    fixtures::{self, config, response},
    mock_history, receipt,
};
use serde_json::{Value, json};
use std::time::Duration;
use tokio::{net::TcpListener, time::timeout};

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
    let (client, db) = mock_history(uuid::Uuid::new_v4(), vec![receipt(0, 1)]).await;
    attach_history(&state, client);
    let (channel, events) = channel();
    let session = state.sessions.create("main");
    let answer = state
        .run_agent("main", Some(session), None, agent_request("2 * 3"), channel)
        .await
        .unwrap();
    assert_eq!(answer.answer.as_deref(), Some("6"));
    let turn = state.sessions.begin("main", session).unwrap();
    assert_eq!(turn.history().len(), 1);
    assert_eq!(turn.history()[0].user, "2 * 3");
    assert_eq!(turn.history()[0].assistant, "6");
    assert!(state.streams.is_empty());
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
    let writes = db.await.unwrap();
    assert!(
        writes[0]
            .0
            .starts_with(&format!("POST /api/sessions/{session}/runs "))
    );
    assert_eq!(writes[0].1["assistant"], "6");
    assert_eq!(&writes[0].1["runId"], id);
    assert_eq!(writes[0].1["status"], "succeeded");
    assert!(writes[0].1["startedAtMs"].as_u64().unwrap() > 0);
    let saved = answer.saved.unwrap();
    assert_eq!(writes[0].1["durationMs"], saved.duration_ms);
    assert_eq!(writes[0].1["runId"], saved.run_id.to_string());
    let log = &writes[0].1["events"];
    assert_eq!(log[1]["content"], "先计算");
    assert_eq!(log[2]["usage"]["totalTokens"], 101);
    assert_eq!(log[3]["arguments"]["operator"], "multiply");
    assert_eq!(log[4]["success"], true);
    assert!(!log.to_string().contains("private-fragment"));
    assert!(!log.to_string().contains("toolCallReady"));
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
            .run_agent("main", None, None, agent_request(" "), events)
            .await
            .unwrap()
            .answer,
        None
    );
    let messages = receiver.try_iter().collect::<Vec<_>>();
    assert_eq!(messages.len(), 2);
    assert_eq!(messages[1]["type"], "runFailed");
    assert_eq!(messages[1]["error"], "invalidRequest");
    let broken = tauri::ipc::Channel::new(|_| Err(std::io::Error::other("closed").into()));
    assert!(
        state
            .run_agent("main", None, None, agent_request("test"), broken)
            .await
            .is_err()
    );
    assert!(state.streams.is_empty());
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
    let (client, db) = mock_history(uuid::Uuid::new_v4(), vec![receipt(0, 1)]).await;
    attach_history(&state, client);
    let session_id = state.sessions.create("main");
    let run = state.run_agent(
        "main",
        Some(session_id),
        None,
        agent_request("test"),
        events,
    );
    let cancel = async {
        let (_socket, _) = listener.accept().await.unwrap();
        assert!(!state.streams.cancel("other", id));
        assert!(state.streams.cancel("main", id));
    };
    let (result, ()) = timeout(Duration::from_secs(5), async { tokio::join!(run, cancel) })
        .await
        .unwrap();
    let outcome = result.unwrap();
    assert_eq!(outcome.answer, None);
    assert!(outcome.saved.is_some());
    let events = receiver.try_iter().collect::<Vec<_>>();
    assert_eq!(events.len(), 3);
    assert_eq!(events[2]["type"], "runCancelled");
    let writes = db.await.unwrap();
    assert_eq!(writes[0].1["runId"], events[0]["runId"]);
    assert_eq!(writes[0].1["status"], "cancelled");
    assert!(writes[0].1["assistant"].is_null());
    assert!(writes[0].1["errorCode"].is_null());
    assert_eq!(writes[0].1["events"][0]["type"], "roundStarted");
    assert_eq!(
        state.sessions.begin("main", session_id).unwrap().revision(),
        1
    );
    assert!(
        state
            .sessions
            .begin("main", session_id)
            .unwrap()
            .history()
            .is_empty()
    );
    assert!(state.streams.is_empty());
}

#[tokio::test]
async fn dropping_an_in_flight_agent_releases_the_stream_and_turn() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let state = ModelState::new(config(format!(
        "http://{}/v1",
        listener.local_addr().unwrap()
    )));
    let session = state.sessions.create("main");
    let (events, _receiver) = channel();
    let mut run =
        Box::pin(state.run_agent("main", Some(session), None, agent_request("test"), events));
    assert!(futures::poll!(&mut run).is_pending());
    assert!(!state.streams.is_empty());
    assert!(state.sessions.begin("main", session).is_err());
    drop(run);
    assert!(state.streams.is_empty());
    assert!(
        state
            .sessions
            .begin("main", session)
            .unwrap()
            .history()
            .is_empty()
    );
}
