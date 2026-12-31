pub mod agent;
pub mod api_config;
pub mod commands;
pub mod context;
mod database;
pub mod gaia;
pub mod llm;
pub mod models;
pub mod session;
pub mod tools;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    use tauri::Manager;
    let filter = tracing_subscriber::EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| "off,tauri_agent_app_lib=info".into());
    let _ = tracing_subscriber::fmt().with_env_filter(filter).try_init();
    tauri::Builder::default()
        .manage(commands::ModelState::new(
            api_config::ApiConfig::for_desktop(),
        ))
        .on_page_load(|webview, payload| {
            if matches!(payload.event(), tauri::webview::PageLoadEvent::Started) {
                webview
                    .state::<commands::ModelState>()
                    .disconnect(webview.label(), None);
            }
        })
        .invoke_handler(tauri::generate_handler![
            commands::history::session_connect,
            commands::history::session_refresh,
            commands::history::session_disconnect,
            commands::history::session_create,
            commands::history::session_open,
            commands::history::session_delete,
            commands::runs::session_select_run,
            commands::runs::history_list_runs,
            commands::runs::history_load_run,
            commands::runs::history_run_events,
            commands::agent::agent_run,
            commands::agent::agent_cancel,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
