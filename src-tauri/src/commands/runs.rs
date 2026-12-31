use super::ModelState;
use crate::database::{DatabaseClient, EventPage, RunDetail, RunInfo};
use tauri::{State, Webview};
use uuid::Uuid;

// Re-check the window binding after network I/O in case the user signed out.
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
