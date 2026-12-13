use std::{collections::HashMap, env, path::Path};

use anyhow::{Context, Result, anyhow};
use tauri_agent_app_lib::api_config::ApiConfig;

pub fn config_from_env() -> Result<(ApiConfig, String)> {
    let env_path = Path::new(env!("CARGO_MANIFEST_DIR")).join(".env");
    let values: HashMap<String, String> = dotenvy::from_path_iter(&env_path)
        .context("Cannot read src-tauri/.env. Create it using .env.example.")?
        .collect::<std::result::Result<_, _>>()
        .map_err(|_| anyhow!("Cannot parse src-tauri/.env. Check the file format."))?;
    let value = |key: &str| env::var(key).ok().or_else(|| values.get(key).cloned());

    let model = value("OPENAI_MODEL")
        .filter(|model| !model.trim().is_empty())
        .context("Set OPENAI_MODEL in src-tauri/.env to the model ID.")?;
    let config = ApiConfig {
        base_url: value("OPENAI_BASE_URL").unwrap_or_else(|| "https://api.openai.com/v1".into()),
        api_key: value("OPENAI_API_KEY").unwrap_or_default(),
        system_prompt: String::new(),
    };
    Ok((config, model))
}

// Some binaries use fixed prompts to verify a specific tool sequence.
#[allow(dead_code)]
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
