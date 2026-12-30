//! Shared model configuration and per-window login bindings.
use super::streams::StreamRegistry;
use crate::{
    agent::ResponsesAdapter,
    api_config::ApiConfig,
    database::DatabaseClient,
    session::{SessionManager, SessionTurn},
};
use async_openai::{Client, config::OpenAIConfig};
use std::{collections::HashMap, sync::Mutex};
use tauri::ipc::InvokeError;
use uuid::Uuid;

const EXPIRED: &str = "登录状态已变更，请重新登录。";

struct Binding {
    id: Uuid,
    database: Option<DatabaseClient>,
}

pub(crate) struct ModelState {
    pub(super) sessions: SessionManager,
    bindings: Mutex<HashMap<String, Binding>>,
    pub(super) endpoint: Result<ModelEndpoint, String>,
    pub(super) streams: StreamRegistry,
}

pub(super) struct ModelEndpoint {
    pub(super) client: Client<OpenAIConfig>,
    pub(super) config: ApiConfig,
    pub(super) adapter: ResponsesAdapter,
}

impl ModelState {
    pub(crate) fn new(config: ApiConfig) -> Self {
        let endpoint = config
            .create_client()
            .map(|client| {
                let adapter = ResponsesAdapter::new(client.clone(), config.clone());
                ModelEndpoint {
                    client,
                    config,
                    adapter,
                }
            })
            .map_err(|error| {
                format!("请检查 src-tauri/src/model_constants.local.rs 中的模型配置。{error}")
            });
        Self {
            sessions: SessionManager::default(),
            bindings: Mutex::default(),
            endpoint,
            streams: StreamRegistry::default(),
        }
    }

    pub(super) fn endpoint(&self) -> Result<&ModelEndpoint, InvokeError> {
        self.endpoint
            .as_ref()
            .map_err(|error| InvokeError::from(error.clone()))
    }

    pub(crate) fn disconnect(&self, label: &str, id: Option<Uuid>) {
        let mut bindings = self.bindings.lock().unwrap();
        if id.is_none() || bindings.get(label).is_some_and(|b| Some(b.id) == id) {
            bindings.remove(label);
            self.sessions.clear(label);
        }
    }

    pub(super) fn start_login(&self, label: &str, id: Uuid) {
        let mut bindings = self.bindings.lock().unwrap();
        self.sessions.clear(label);
        bindings.insert(label.to_owned(), Binding { id, database: None });
    }

    pub(super) fn finish_login(
        &self,
        label: &str,
        id: Uuid,
        database: DatabaseClient,
    ) -> Result<(), &'static str> {
        let mut bindings = self.bindings.lock().unwrap();
        let binding = bindings
            .get_mut(label)
            .filter(|b| b.id == id)
            .ok_or(EXPIRED)?;
        binding.database = Some(database);
        Ok(())
    }

    pub(super) fn with_database<T>(
        &self,
        label: &str,
        id: Uuid,
        action: impl FnOnce(&DatabaseClient) -> Result<T, &'static str>,
    ) -> Result<T, &'static str> {
        let bindings = self.bindings.lock().unwrap();
        let database = bindings
            .get(label)
            .filter(|b| b.id == id)
            .and_then(|b| b.database.as_ref())
            .ok_or(EXPIRED)?;
        action(database)
    }

    // Get the turn and its account under the same lock so a concurrent login cannot mix them.
    pub(super) fn begin_turn(
        &self,
        label: &str,
        session_id: Option<Uuid>,
    ) -> Result<(Option<SessionTurn>, Option<DatabaseClient>), InvokeError> {
        let Some(id) = session_id else {
            return Ok((None, None));
        };
        let bindings = self.bindings.lock().unwrap();
        let turn = self
            .sessions
            .begin(label, id)
            .map_err(|error| InvokeError::from(error.to_string()))?;
        let database = bindings
            .get(label)
            .and_then(|binding| binding.database.clone());
        Ok((Some(turn), database))
    }
}

pub(super) fn validate_desktop_model(model: &str) -> Result<(), InvokeError> {
    match model {
        "qwen3.8-flash" | "qwen3.8-max" => Ok(()),
        _ => Err(InvokeError::from("请选择可用的模型。")),
    }
}
