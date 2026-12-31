use super::ModelState;
use crate::{
    database::{DatabaseClient, EventPage, RunDetail, RunInfo, SavedExchange},
    session::LastExchange,
};
use tauri::{State, Webview};
use uuid::Uuid;

// Reads do not take a turn lock or change the selected version. Re-check the
// window binding after network I/O in case the user signed out while waiting.
async fn read_history<T, F, Fut>(
    state: &ModelState,
    label: &str,
    connection: Uuid,
    fetch: F,
) -> Result<T, &'static str>
where
    F: FnOnce(DatabaseClient) -> Fut,
    Fut: std::future::Future<Output = anyhow::Result<T>>,
{
    let client = state.with_database(label, connection, |db| Ok(db.clone()))?;
    let result = fetch(client).await;
    state.with_database(label, connection, |_| {
        result.map_err(|_| "读取执行记录失败，请检查网络或重新加载对话。")
    })
}

#[tauri::command]
pub(crate) async fn history_list_runs(
    state: State<'_, ModelState>,
    webview: Webview,
    connection_id: Uuid,
    exchange_id: Uuid,
) -> Result<Vec<RunInfo>, &'static str> {
    read_history(&state, webview.label(), connection_id, |db| async move {
        db.list_runs(exchange_id).await
    })
    .await
}

#[tauri::command]
pub(crate) async fn history_load_run(
    state: State<'_, ModelState>,
    webview: Webview,
    connection_id: Uuid,
    run_id: Uuid,
) -> Result<RunDetail, &'static str> {
    read_history(&state, webview.label(), connection_id, |db| async move {
        db.load_run(run_id).await
    })
    .await
}

#[tauri::command]
pub(crate) async fn history_run_events(
    state: State<'_, ModelState>,
    webview: Webview,
    connection_id: Uuid,
    run_id: Uuid,
    cursor: i32,
) -> Result<EventPage, &'static str> {
    read_history(&state, webview.label(), connection_id, |db| async move {
        db.run_events(run_id, cursor).await
    })
    .await
}

#[tauri::command]
pub(crate) async fn session_select_run(
    state: State<'_, ModelState>,
    webview: Webview,
    connection_id: Uuid,
    session_id: Uuid,
    displayed_run_id: Uuid,
    run_id: Uuid,
) -> Result<SavedExchange, &'static str> {
    state
        .select_run(
            webview.label(),
            connection_id,
            session_id,
            displayed_run_id,
            run_id,
        )
        .await
}

impl ModelState {
    pub(super) async fn select_run(
        &self,
        label: &str,
        connection_id: Uuid,
        session_id: Uuid,
        displayed_run_id: Uuid,
        run_id: Uuid,
    ) -> Result<SavedExchange, &'static str> {
        if displayed_run_id == run_id {
            return Err("当前已选中该回答。");
        }
        let (client, mut turn) = self.with_database(label, connection_id, |client| {
            let turn = self
                .sessions
                .begin(label, session_id)
                .map_err(|_| "对话不可用或正在使用中。")?;
            Ok((client.clone(), turn))
        })?;
        let id = turn.prepare_retry(displayed_run_id, None)?;
        let selected = client
            .select_run(session_id, id, run_id, turn.revision(), turn.position())
            .await?;
        self.with_database(label, connection_id, |_| {
            let item = selected.exchange;
            let pair = item.context_pair().ok_or("该版本没有完整回答。")?;
            turn.acknowledge(
                selected.revision,
                LastExchange {
                    id,
                    run_id,
                    user: pair.user.clone(),
                    answered: true,
                },
            );
            if !turn.commit(pair.user, pair.assistant) {
                return Err("会话已关闭。");
            }
            Ok(item)
        })
    }
}
