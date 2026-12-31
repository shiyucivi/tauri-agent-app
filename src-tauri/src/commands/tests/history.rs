use super::{
    AgentRequest, DatabaseClient, ModelState, agent_request, attach_history, channel, chunk,
    fixtures::{self, config, response},
    mock_history, mock_stream, receipt,
};
use crate::database::{CommitRun, RunStatus};
use serde_json::{Value, json};

#[tokio::test]
async fn history_checks_account_on_refresh_and_uses_latest_token() {
    let user = uuid::Uuid::new_v4();
    let id = uuid::Uuid::new_v4();
    let list = json!({"userId":user,"sessions":[{"id":id,"title":"标题","model":"m"}]});
    let (client, server) = mock_history(
        user,
        vec![
            ("200 OK", list),
            ("200 OK", json!({"id":uuid::Uuid::new_v4()})),
            ("200 OK", json!({"id":user})),
            ("204 No Content", Value::Null),
        ],
    )
    .await;
    assert_eq!(client.list_sessions().await.unwrap()[0].id, id);
    let active = client.clone();
    assert!(
        client
            .update_access_token("wrong-account".into())
            .await
            .is_err()
    );
    client
        .update_access_token("fresh-token".into())
        .await
        .unwrap();
    assert!(active.delete_session(id).await.unwrap());
    let requests = server.await.unwrap();
    for (index, token) in ["test-token", "wrong-account", "fresh-token", "fresh-token"]
        .iter()
        .enumerate()
    {
        let headers = requests[index].0.to_lowercase();
        assert!(!headers.contains("apikey:"));
        assert!(headers.contains(&format!("authorization: bearer {token}")));
    }
    assert!(requests[0].0.starts_with("GET /api/sessions "));
    assert!(requests[1].0.starts_with("GET /api/auth/me "));
    assert!(requests[2].0.starts_with("GET /api/auth/me "));
    assert!(
        requests[3]
            .0
            .starts_with(&format!("DELETE /api/sessions/{id} "))
    );
    assert!(requests.iter().all(|(_, body)| body.is_null()));
}

#[test]
fn history_accepts_only_https_or_local_http_origins() {
    let new = |url| DatabaseClient::new(url, uuid::Uuid::new_v4(), "token".into());
    for url in [
        "https://example.test",
        "http://127.0.0.1:3000",
        "http://[::1]:3000",
    ] {
        assert!(new(url).is_ok());
    }
    for url in [
        "http://example.test",
        "https://user@example.test",
        "https://example.test/path",
        "https://example.test?x=y",
        "https://example.test/#hash",
        "file:///data",
    ] {
        assert!(new(url).is_err());
    }
}

#[tokio::test]
async fn history_rejects_wrong_owner_and_unconfirmed_writes_but_allows_local_only_deletion() {
    let (client, server) = mock_history(
        uuid::Uuid::new_v4(),
        vec![
            (
                "200 OK",
                json!({"userId":uuid::Uuid::new_v4(),"sessions":[]}),
            ),
            ("404 Not Found", json!({"code":"session_not_found"})),
            (
                "503 Service Unavailable",
                json!({"message":"private details"}),
            ),
            ("200 OK", json!({"unexpected":true})),
        ],
    )
    .await;
    let id = uuid::Uuid::new_v4();
    assert!(client.list_sessions().await.is_err());
    assert!(!client.delete_session(id).await.unwrap());
    let run = CommitRun {
        exchange_id: None,
        expected_revision: 0,
        run_id: uuid::Uuid::new_v4(),
        started_at_ms: 100,
        duration_ms: 2,
        model: "m",
        user: "问题",
        assistant: Some("答"),
        status: RunStatus::Succeeded,
        error_code: None,
        events: &[],
        summary: None,
    };
    let message = client.commit_run(id, 0, &run).await.unwrap_err();
    assert!(message.contains("无法确认"));
    assert!(!message.contains("private"));
    let writes = server.await.unwrap();
    assert_eq!(writes[2].1, writes[3].1);
    assert_eq!(writes.len(), 4);
}

#[tokio::test]
async fn history_rejects_stale_login_and_truncated_history() {
    let state = ModelState::new(config("http://127.0.0.1:1/v1".into()));
    let old = uuid::Uuid::new_v4();
    let (client, server) = mock_history(
        uuid::Uuid::new_v4(),
        vec![(
            "200 OK",
            json!({
                "summary":null, "revision":2, "exchangeCount":2,
                "exchanges":[{"position":0,"exchangeId":uuid::Uuid::new_v4(),"runId":uuid::Uuid::new_v4(),"model":"m","status":"succeeded","user":"hello","assistant":"answer","metrics":{}}]
            }),
        )],
    )
    .await;
    state.start_login("main", old);
    let login = attach_history(&state, client.clone());
    assert!(state.finish_login("main", old, client).is_err());
    state.disconnect("main", Some(old));
    let id = uuid::Uuid::new_v4();
    assert!(state.open_conversation("main", login, id).await.is_err());
    assert!(state.sessions.begin("main", id).is_err());
    server.await.unwrap();
}

#[tokio::test]
async fn history_conflict_does_not_publish_the_uncommitted_exchange() {
    let (url,model) = mock_stream(vec![json!({"type":"response.completed","sequence_number":1,"response":response(json!("first"))})]).await;
    let state = ModelState::new(config(url));
    let (client, server) = mock_history(
        uuid::Uuid::new_v4(),
        vec![("409 Conflict", json!({"code":"session_conflict"}))],
    )
    .await;
    attach_history(&state, client);
    let id = state.sessions.create("main");
    let (events, _receiver) = channel();
    let err = state
        .run_agent("main", Some(id), None, agent_request("question"), events)
        .await
        .unwrap_err();
    assert!(err.0.as_str().unwrap().contains("已更新或已删除"));
    assert!(
        state
            .sessions
            .begin("main", id)
            .unwrap()
            .history()
            .is_empty()
    );
    model.await.unwrap();
    server.await.unwrap();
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
                .run_agent("main", Some(id), None, request, events)
                .await
                .unwrap()
                .answer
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
async fn first_failure_retries_only_the_write_and_the_next_run_has_empty_context() {
    let completed = json!({"type":"response.completed","sequence_number":1,
        "response":response(json!("ok"))});
    let sse = |event: Value| {
        (
            "200 OK".into(),
            "text/event-stream".into(),
            format!("data: {event}\n\n"),
        )
    };
    let (url, model) =
        fixtures::mock_responses(vec![sse(chunk(json!("partial"))), sse(completed)]).await;
    let state = ModelState::new(config(url));
    let (client, db) = mock_history(
        uuid::Uuid::new_v4(),
        vec![
            ("503 Service Unavailable", Value::Null),
            receipt(0, 1),
            receipt(1, 2),
        ],
    )
    .await;
    attach_history(&state, client);
    let id = state.sessions.create("main");
    for (question, answer) in [("failed first", None), ("next", Some("ok"))] {
        let (events, _rx) = channel();
        let result = state
            .run_agent("main", Some(id), None, agent_request(question), events)
            .await
            .unwrap();
        assert_eq!(result.answer.as_deref(), answer);
    }
    let requests = model.await.unwrap();
    let input = requests[1].1["input"].as_array().unwrap();
    assert_eq!(input.len(), 1);
    assert_eq!(input[0]["content"], "next");
    let writes = db.await.unwrap();
    assert_eq!(writes[0].1, writes[1].1);
    assert_eq!(writes[0].1["status"], "failed");
    assert_eq!(writes[2].1["expectedRevision"], 1);
    assert_ne!(writes[2].1["runId"], writes[0].1["runId"]);
    let turn = state.sessions.begin("main", id).unwrap();
    assert_eq!(
        (turn.revision(), turn.exchange_count(), turn.history().len()),
        (2, 2, 1)
    );
    assert_eq!(turn.history()[0].user, "next");
}

#[tokio::test]
async fn retrying_an_unanswered_tail_keeps_the_previous_success_in_context() {
    let sid = uuid::Uuid::new_v4();
    let eid = uuid::Uuid::new_v4();
    let failed = uuid::Uuid::new_v4();
    let (client,db) = mock_history(uuid::Uuid::new_v4(), vec![
        ("200 OK",json!({"revision":3,"exchangeCount":2,"summary":null,"exchanges":[
            {"position":0,"exchangeId":uuid::Uuid::new_v4(),"runId":uuid::Uuid::new_v4(),
             "model":"m","user":"first","assistant":"prior","status":"succeeded","metrics":{}},
            {"position":1,"exchangeId":eid,"runId":failed,"model":"m","user":"again",
             "assistant":null,"status":"failed","errorCode":"streamInterrupted","metrics":{}}
        ]})),
        ("200 OK",json!({"revision":4,"exchangeId":eid,"position":1,"runId":"$RUN_ID"})),
    ]).await;
    let (url, model) = mock_stream(vec![
        json!({"type":"response.completed","sequence_number":1,
        "response":response(json!("recovered"))}),
    ])
    .await;
    let state = ModelState::new(config(url));
    let login = attach_history(&state, client);
    state.open_conversation("main", login, sid).await.unwrap();
    let (events, _rx) = channel();
    state
        .run_agent(
            "main",
            Some(sid),
            Some(failed),
            agent_request("again"),
            events,
        )
        .await
        .unwrap();
    let (_, body) = model.await.unwrap();
    assert_eq!(body["input"][1]["content"], "prior");
    assert_eq!(body["input"][2]["content"], "again");
    let calls = db.await.unwrap();
    assert_eq!(calls[1].1["exchangeId"], json!(eid));
    assert_eq!(calls[1].1["expectedRevision"], 3);
    assert_ne!(calls[1].1["runId"], json!(failed));
    let turn = state.sessions.begin("main", sid).unwrap();
    assert_eq!(
        (turn.revision(), turn.exchange_count(), turn.history().len()),
        (4, 2, 2)
    );
    assert_eq!(turn.history()[1].assistant, "recovered");
}

#[tokio::test]
async fn regenerating_omits_the_old_answer_and_selection_changes_the_followup() {
    let session = uuid::Uuid::new_v4();
    let exchange = uuid::Uuid::new_v4();
    let original = uuid::Uuid::new_v4();
    let saved = json!({"position":0,"exchangeId":exchange,"runId":original,"model":"qwen3.8-max",
        "status":"succeeded","user":"question","assistant":"old","metrics":{},
        "versions":[{"runId":original,"model":"qwen3.8-max"}]});
    let attempt = |revision| {
        (
            "200 OK",
            json!({"revision":revision,"exchangeId":exchange,
        "position":0,"runId":"$RUN_ID"}),
        )
    };
    let (client, db) = mock_history(
        uuid::Uuid::new_v4(),
        vec![
            (
                "200 OK",
                json!({"exchangeCount":1,"revision":1,"exchanges":[saved],
            "summary":{"model":"qwen3.8-max","text":"includes old","covered":1}}),
            ),
            attempt(2),
            attempt(3),
            ("409 Conflict", Value::Null),
            ("200 OK", json!({"revision":4,"exchange":saved})),
            receipt(1, 5),
        ],
    )
    .await;
    let sse = |v: Value| {
        (
            "200 OK".into(),
            "text/event-stream".into(),
            format!("data: {v}\n\n"),
        )
    };
    let success = |answer| {
        sse(
            json!({"type":"response.completed","sequence_number":1,"response":response(json!(answer))}),
        )
    };
    let (url, model) = fixtures::mock_responses(vec![
        sse(chunk(json!("partial"))),
        success("new"),
        success("next"),
    ])
    .await;
    let state = ModelState::new(config(url));
    let login = attach_history(&state, client);
    state
        .open_conversation("main", login, session)
        .await
        .unwrap();
    for (anchor, text) in [(original, "changed"), (uuid::Uuid::new_v4(), "question")] {
        let (events, _rx) = channel();
        assert!(
            state
                .run_agent(
                    "main",
                    Some(session),
                    Some(anchor),
                    agent_request(text),
                    events
                )
                .await
                .is_err()
        );
    }
    let (events, _rx) = channel();
    assert!(
        state
            .run_agent(
                "main",
                Some(session),
                Some(original),
                agent_request("question"),
                events
            )
            .await
            .unwrap()
            .answer
            .is_none()
    );
    {
        let turn = state.sessions.begin("main", session).unwrap();
        assert_eq!(turn.history()[0].assistant, "old");
        assert_eq!(turn.summary.snapshot().unwrap().text, "includes old");
        assert_eq!((turn.revision(), turn.exchange_count()), (2, 1));
    }
    let (events, rx) = channel();
    let req = AgentRequest {
        model: "qwen3.8-flash".into(),
        message: "question".into(),
    };
    state
        .run_agent("main", Some(session), Some(original), req, events)
        .await
        .unwrap();
    let latest = serde_json::from_value(rx.try_iter().next().unwrap()["runId"].clone()).unwrap();
    assert!(
        state
            .select_run("main", login, session, latest, original)
            .await
            .is_err()
    );
    {
        let turn = state.sessions.begin("main", session).unwrap();
        assert_eq!(turn.history().len(), 1);
        assert_eq!(turn.history()[0].assistant, "new");
        assert!(turn.summary.snapshot().is_none());
        assert_eq!(turn.revision(), 3);
    }
    state
        .select_run("main", login, session, latest, original)
        .await
        .unwrap();
    let (events, _rx) = channel();
    state
        .run_agent(
            "main",
            Some(session),
            None,
            agent_request("follow up"),
            events,
        )
        .await
        .unwrap();
    let requests = model.await.unwrap();
    for (_, req) in &requests[..2] {
        assert_eq!(req["input"].as_array().unwrap().len(), 1);
        assert_eq!(req["input"][0]["content"], "question");
    }
    assert_eq!(requests[1].1["model"], "qwen3.8-flash");
    assert_eq!(requests[2].1["input"][1]["content"], "old");
    assert_eq!(requests[2].1["input"][2]["content"], "follow up");
    let calls = db.await.unwrap();
    assert_eq!(calls[1].1["exchangeId"], json!(exchange));
    assert_eq!(calls[2].1["exchangeId"], json!(exchange));
    assert!(calls[3].0.starts_with(&format!(
        "PUT /api/sessions/{session}/exchanges/{exchange}/selected-run "
    )));
    assert_eq!(calls[4].1, json!({"runId":original,"expectedRevision":3}));
    assert_eq!(calls[5].1["expectedRevision"], 4);
    assert!(calls[5].1.get("exchangeId").is_none());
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
    let (client, db) = mock_history(
        uuid::Uuid::new_v4(),
        vec![
            receipt(0,1), receipt(1,2), receipt(0,1),
            ("200 OK", json!({
                "summary":{"model":"qwen3.8-max","text":"摘要","covered":1}, "revision":5, "exchangeCount":3,
                "exchanges":[
                    {"position":0,"exchangeId":uuid::Uuid::new_v4(),"runId":uuid::Uuid::new_v4(),"model":"m","status":"succeeded","user":"我在上海","assistant":"上海","metrics":{}},
                    {"position":1,"exchangeId":uuid::Uuid::new_v4(),"runId":uuid::Uuid::new_v4(),"model":"m","status":"failed","user":"断流问题","assistant":null,"errorCode":"streamInterrupted","metrics":{}},
                    {"position":2,"exchangeId":uuid::Uuid::new_v4(),"runId":uuid::Uuid::new_v4(),"model":"m","status":"cancelled","user":"已取消","assistant":null,"metrics":{}}
                ]
            })),
            receipt(3,6), receipt(4,7),
        ],
    )
    .await;
    let login = attach_history(&state, client.clone());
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
            .run_agent("main", Some(id), None, request, events)
            .await
            .unwrap();
        assert_eq!(answer.answer.as_deref(), expected);
        if message == "独立问题" {
            state.disconnect("main", Some(login));
            let next = attach_history(&state, client.clone());
            let saved = state.open_conversation("main", next, first).await.unwrap();
            assert_eq!(saved.len(), 3);
            assert_eq!(saved[0].user, "我在上海");
            assert_eq!(
                saved[1].error_code,
                Some(crate::agent::AgentError::StreamInterrupted)
            );
            assert!(saved[2].context_pair().is_none());
            assert_eq!(
                state
                    .sessions
                    .begin("main", first)
                    .unwrap()
                    .summary
                    .snapshot()
                    .unwrap()
                    .text,
                "摘要"
            );
        }
    }
    let requests = server.await.unwrap();
    let writes = db.await.unwrap();
    assert_eq!(writes[0].1["user"], "我在上海");
    assert_eq!(writes[0].1["assistant"], "上海");
    assert_eq!(writes[0].1["expectedRevision"], 0);
    assert_eq!(writes[0].1["model"], "qwen3.8-max");
    assert_eq!(writes[0].1.get("summary"), Some(&Value::Null));
    assert!(writes[0].1.get("pair").is_none());
    assert_eq!(writes[1].1["user"], "断流问题");
    assert_eq!(writes[1].1["expectedRevision"], 1);
    assert_eq!(writes[1].1["status"], "failed");
    assert_eq!(writes[1].1["errorCode"], "streamInterrupted");
    assert_eq!(writes[1].1["events"][1]["content"], "未完成");
    assert!(writes[1].1["assistant"].is_null());
    assert!(writes[1].1["summary"].is_null());
    assert_eq!(writes[2].1["user"], "独立问题");
    assert!(
        writes[3]
            .0
            .starts_with(&format!("GET /api/sessions/{first} "))
    );
    assert_eq!(writes[4].1["expectedRevision"], 5);
    assert_eq!(writes[5].1["expectedRevision"], 6);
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
            .run_agent("main", Some(first), None, agent_request("已删除"), events)
            .await
            .is_err()
    );
}

#[tokio::test]
async fn read_run_metadata_and_event_pages_independently() {
    let eid = uuid::Uuid::new_v4();
    let rid = uuid::Uuid::new_v4();
    let mut data = json!({"runId":rid, "attempt":1, "model":"m", "selected":true, "status":"succeeded",
        "errorCode":null, "metrics":{"durationMs":0, "rounds":2, "toolCalls":0, "usage":{"totalTokens":18}}});
    let list = json!([data]);
    data["assistant"] = json!("answer");
    data["exchangeId"] = json!(eid);
    let (client, server) = mock_history(
        uuid::Uuid::new_v4(),
        vec![
            ("200 OK", list),
            ("200 OK", data),
            ("200 OK", json!({"runId":rid,"nextCursor":null,"events":[]})),
            ("200 OK", json!({"runId":rid,"nextCursor":1,"events":[]})),
        ],
    )
    .await;
    let attempts = client.list_runs(eid).await.unwrap();
    assert_eq!(attempts[0].metrics.duration_ms, Some(0));
    assert_eq!(
        attempts[0].metrics.usage.as_ref().unwrap()["totalTokens"],
        18
    );
    assert_eq!(
        client.load_run(rid).await.unwrap().assistant.as_deref(),
        Some("answer")
    );
    assert!(client.run_events(rid, 1).await.unwrap().events.is_empty());
    assert!(client.run_events(rid, 1).await.is_err());
    assert!(client.run_events(rid, -1).await.is_err());
    let requests = server.await.unwrap();
    assert!(
        requests[0]
            .0
            .starts_with(&format!("GET /api/exchanges/{eid}/runs "))
    );
    assert!(requests[1].0.starts_with(&format!("GET /api/runs/{rid} ")));
    assert!(
        requests[2]
            .0
            .starts_with(&format!("GET /api/runs/{rid}/events?cursor=1 "))
    );
}
