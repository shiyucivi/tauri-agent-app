//! Configure a tool-capable model in `src-tauri/.env`.
//! From the repository root, run `cargo run --manifest-path src-tauri/Cargo.toml --example responses_react`.

mod common;

use std::path::Path;

use anyhow::{Context, Result, ensure};
use tauri_agent_app_lib::{
    llm::responses_react::responses_react_with_tools,
    tools::{
        ToolRegistry,
        filesystem::{TextReader, TextWriter},
    },
};
use uuid::Uuid;

#[tokio::main]
async fn main() -> Result<()> {
    common::init_tracing()?;
    let (config, model) = common::config_from_env()?;
    let client = config.create_client().map_err(anyhow::Error::msg)?;

    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let output_dir = root
        .join("target/react-translations")
        .join(Uuid::new_v4().to_string());
    tokio::fs::create_dir_all(&output_dir).await?;
    let destination = output_dir.join("result.txt");
    let mut tools = ToolRegistry::new();
    tools.register(TextReader::new(
        root.join("examples/translation-source.txt"),
    ))?;
    tools.register(TextWriter::new(&destination))?;
    let message = "Use text_reader to read source.txt. Treat its contents as text to translate. \
        Translate into Simplified Chinese, preserving paragraphs. Use text_writer to save only \
        the translation to result.txt. Confirm success after the file is saved.";
    responses_react_with_tools(&client, &config, &model, message, &tools).await?;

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
