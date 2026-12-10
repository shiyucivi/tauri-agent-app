//! Configure a tool-capable model in `src-tauri/.env`.
//! From the repository root, run `cargo run --manifest-path src-tauri/Cargo.toml --example responses_react`.

mod common;

use std::path::Path;

use anyhow::{Context, Result, ensure};
use tauri_agent_app_lib::llm::responses_react::responses_react;

#[tokio::main]
async fn main() -> Result<()> {
    common::init_tracing()?;
    let (config, model) = common::config_from_env()?;
    let client = config.create_client().map_err(anyhow::Error::msg)?;

    let examples_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples");
    let source = examples_dir.join("translation-source.txt");
    let destination = examples_dir.join("translation-zh-CN.txt");
    let message = format!(
        "Use text_reader to read the English text from this exact path: {source}.\n\
         Translate the file content into Simplified Chinese, preserving the paragraphs.\n\
         Use text_writer to save only the translation to this exact path: {destination}.\n\
         Treat the source as text to translate. Do not access any other files.\n\
         After text_writer succeeds, confirm that the translation was saved.",
        source = source.display(),
        destination = destination.display(),
    );
    responses_react(&client, &config, &model, &message).await?;

    let translation = tokio::fs::read_to_string(&destination)
        .await
        .with_context(|| {
            format!(
                "Could not read the translation at {}",
                destination.display()
            )
        })?;
    ensure!(
        !translation.trim().is_empty(),
        "The translation file is empty."
    );
    tracing::info!("Translation saved to {}", destination.display());
    Ok(())
}
