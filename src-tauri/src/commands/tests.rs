//! Common IPC fixtures for the desktop command tests.
use super::ModelState;
use crate::{agent::AgentRequest, api_config::ApiConfig, database::DatabaseClient};
use serde_json::{Value, json};
use tokio::task::JoinHandle;

#[path = "../../tests/support/responses.rs"]
mod fixtures;
use fixtures::{mock_response, response};

mod agent;
mod history;
mod state;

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

fn receipt(position: usize, revision: u64) -> (&'static str, Value) {
    (
        "200 OK",
        json!({"position":position,"revision":revision,"exchangeId":uuid::Uuid::new_v4(),"runId":"$RUN_ID"}),
    )
}

async fn mock_history(
    owner: uuid::Uuid,
    responses: Vec<(&str, Value)>,
) -> (DatabaseClient, JoinHandle<Vec<(String, Value)>>) {
    let (url, server) = fixtures::mock_responses(
        responses
            .into_iter()
            .map(|(status, v)| {
                let body = if v.is_null() {
                    String::new()
                } else {
                    v.to_string()
                };
                (status.into(), "application/json".into(), body)
            })
            .collect(),
    )
    .await;
    let database =
        DatabaseClient::new(url.trim_end_matches("/v1///"), owner, "test-token".into()).unwrap();
    (database, server)
}

fn attach_history(state: &ModelState, database: DatabaseClient) -> uuid::Uuid {
    let login = uuid::Uuid::new_v4();
    state.start_login("main", login);
    state.finish_login("main", login, database).unwrap();
    login
}
