use std::{collections::HashMap, env, path::Path};

use anyhow::{Context, Result, anyhow};
use tauri_agent_app_lib::api_config::ApiConfig;

pub fn config_from_env() -> Result<ApiConfig> {
    let env_path = Path::new(env!("CARGO_MANIFEST_DIR")).join(".env");
    let values: HashMap<String, String> = dotenvy::from_path_iter(&env_path)
        .context("无法读取 src-tauri/.env，请参考 .env.example 创建配置文件。")?
        .collect::<std::result::Result<_, _>>()
        .map_err(|_| anyhow!("无法解析 src-tauri/.env，请检查配置文件格式。"))?;
    let value = |key: &str| env::var(key).ok().or_else(|| values.get(key).cloned());

    Ok(ApiConfig {
        base_url: value("OPENAI_BASE_URL").unwrap_or_else(|| "https://api.openai.com/v1".into()),
        api_key: value("OPENAI_API_KEY").unwrap_or_default(),
        model: value("OPENAI_MODEL")
            .filter(|model| !model.trim().is_empty())
            .context("请在 src-tauri/.env 中设置 OPENAI_MODEL，指定模型 ID。")?,
        system_prompt: String::new(),
    })
}

pub fn message_from_args(default: &str) -> String {
    let args: Vec<String> = env::args().skip(1).collect();
    if args.is_empty() {
        default.to_owned()
    } else {
        args.join(" ")
    }
}
mod logging;

pub use logging::init_tracing;
