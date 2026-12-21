pub mod api_config;
pub mod commands;
pub mod context;
pub mod gaia;
pub mod llm;
pub mod models;
pub mod session;
pub mod tools;
pub mod agent;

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
                webview.state::<commands::ModelState>().sessions.clear(webview.label());
            }
        })
        .invoke_handler(tauri::generate_handler![
            commands::session_create,
            commands::session_delete,
            commands::agent_run,
            commands::agent_cancel,
            commands::response_text,
            commands::response_stream,
            commands::cancel_response_stream
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
