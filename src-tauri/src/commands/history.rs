use super::ModelState;
use crate::{
    database::{DatabaseClient, SavedExchange, SessionInfo},
    session::{History, LastExchange, SessionError},
};
use tauri::{State, Webview};
use uuid::Uuid;

const STORAGE: &str = "无法访问云端对话记录，请检查网络和登录状态后重试。";

impl ModelState {
    pub(super) async fn open_conversation(
        &self,
        label: &str,
        connection_id: Uuid,
        session_id: Uuid,
    ) -> Result<Vec<SavedExchange>, &'static str> {
        let database = self.with_database(label, connection_id, |client| Ok(client.clone()))?;
        let saved = database
            .load_session(session_id)
            .await
            .map_err(|_| "无法读取云端对话，请检查网络或重新登录。")?;
        let pairs = saved
            .exchanges
            .iter()
            .filter_map(SavedExchange::context_pair)
            .collect();
        // The user may have signed out while the network request was pending.
        self.with_database(label, connection_id, |_| {
            let history = History {
                pairs,
                summary: saved.summary,
                revision: saved.revision,
                exchange_count: saved.exchanges.len(),
                last: saved.exchanges.last().map(|item| LastExchange {
                    id: item.exchange_id,
                    run_id: item.run_id,
                    user: item.user.clone(),
                    answered: item.assistant.is_some(),
                }),
            };
            self.sessions
                .restore(label, session_id, history)
                .map_err(|_| "对话正在使用中。")?;
            Ok(saved.exchanges)
        })
    }
}

#[tauri::command]
pub(crate) async fn session_connect(
    state: State<'_, ModelState>,
    webview: Webview,
    connection_id: Uuid,
    api_url: String,
    access_token: String,
    user_id: Uuid,
) -> Result<Vec<SessionInfo>, &'static str> {
    let label = webview.label();
    state.start_login(label, connection_id);
    let database = DatabaseClient::new(&api_url, user_id, access_token)
        .map_err(|_| "请检查 VITE_API_URL 中的服务地址。")?;
    let list = database.list_sessions().await.map_err(|_| STORAGE)?;
    state.finish_login(label, connection_id, database)?;
    Ok(list)
}

#[tauri::command]
pub(crate) async fn session_refresh(
    state: State<'_, ModelState>,
    webview: Webview,
    connection_id: Uuid,
    access_token: String,
) -> Result<(), &'static str> {
    let database =
        state.with_database(webview.label(), connection_id, |client| Ok(client.clone()))?;
    database
        .update_access_token(access_token)
        .await
        .map_err(|_| STORAGE)
}

#[tauri::command]
pub(crate) fn session_disconnect(
    state: State<'_, ModelState>,
    webview: Webview,
    connection_id: Uuid,
) {
    state.disconnect(webview.label(), Some(connection_id));
}

#[tauri::command]
pub(crate) fn session_create(
    state: State<'_, ModelState>,
    webview: Webview,
    connection_id: Uuid,
) -> Result<Uuid, &'static str> {
    state.with_database(webview.label(), connection_id, |_| {
        Ok(state.sessions.create(webview.label()))
    })
}

#[tauri::command]
pub(crate) async fn session_open(
    state: State<'_, ModelState>,
    webview: Webview,
    connection_id: Uuid,
    session_id: Uuid,
) -> Result<Vec<SavedExchange>, &'static str> {
    state
        .open_conversation(webview.label(), connection_id, session_id)
        .await
}

#[tauri::command]
pub(crate) async fn session_delete(
    state: State<'_, ModelState>,
    webview: Webview,
    connection_id: Uuid,
    session_id: Uuid,
) -> Result<bool, &'static str> {
    let label = webview.label();
    let (database, _guard) = state.with_database(label, connection_id, |client| {
        let guard = match state.sessions.begin(label, session_id) {
            Ok(turn) => Some(turn),
            Err(SessionError::NotFound) => None,
            Err(SessionError::Busy) => return Err("请先停止当前对话。"),
        };
        Ok((client.clone(), guard))
    })?;
    let deleted = database
        .delete_session(session_id)
        .await
        .map_err(|_| STORAGE)?;
    state.with_database(label, connection_id, |_| {
        Ok(state.sessions.delete(label, session_id) || deleted)
    })
}
