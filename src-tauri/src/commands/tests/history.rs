use super::{
    AgentRequest, DatabaseClient, ModelState, agent_request, attach_history, channel, chunk,
    fixtures::{self, config, response},
    mock_history, mock_stream,
};
use crate::database::AppendExchange;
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
    let pair = crate::session::Exchange {
        user: "问题".into(),
        assistant: "答".into(),
    };
    for _ in 0..2 {
        let message = client
            .append_exchange(
                id,
                AppendExchange {
                    position: 0,
                    model: "m",
                    pair: &pair,
                    events: &[],
                    summary: None,
                },
            )
            .await
            .unwrap_err();
        assert!(message.contains("无法确认"));
        assert!(!message.contains("private"));
    }
    assert_eq!(server.await.unwrap().len(), 4);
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
                "summary":null, "exchangeCount":2,
                "exchanges":[{"position":0,"user":"hello","assistant":"answer","events":[]}]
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
        .run_agent("main", Some(id), agent_request("question"), events)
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
    let (client, db) = mock_history(
        uuid::Uuid::new_v4(),
        vec![
            ("204 No Content", Value::Null),
            ("204 No Content", Value::Null),
            (
                "200 OK",
                json!({
                    "summary":{"model":"qwen3.8-max","text":"摘要","covered":1}, "exchangeCount":1,
                    "exchanges":[{"position":0,"user":"我在上海","assistant":"上海","events":[]}]
                }),
            ),
            ("204 No Content", Value::Null),
            ("204 No Content", Value::Null),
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
            .run_agent("main", Some(id), request, events)
            .await
            .unwrap();
        assert_eq!(answer.as_deref(), expected);
        if message == "独立问题" {
            state.disconnect("main", Some(login));
            let next = attach_history(&state, client.clone());
            let saved = state.open_conversation("main", next, first).await.unwrap();
            assert_eq!(saved.len(), 1);
            assert_eq!(saved[0].pair.user, "我在上海");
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
    assert_eq!(writes[0].1["position"], 0);
    assert_eq!(writes[0].1["model"], "qwen3.8-max");
    assert_eq!(writes[0].1.get("summary"), Some(&Value::Null));
    assert!(writes[0].1.get("pair").is_none());
    assert_eq!(writes[1].1["user"], "独立问题");
    assert!(
        writes[2]
            .0
            .starts_with(&format!("GET /api/sessions/{first} "))
    );
    assert_eq!(writes[3].1["position"], 1);
    assert_eq!(writes[4].1["position"], 2);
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
