pub mod api_config;
pub mod llm;
pub mod models;

#[tauri::command]
async fn chat_complete(
    config: api_config::ApiConfig,
    message: String,
) -> Result<String, tauri::ipc::InvokeError> {
    llm::complete::chat_complete(config, message)
        .await
        .map_err(|error| tauri::ipc::InvokeError::from(error.to_string()))
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let filter = tracing_subscriber::EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| "off,tauri_agent_app_lib=info".into());
    let _ = tracing_subscriber::fmt().with_env_filter(filter).try_init();
    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![chat_complete])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
