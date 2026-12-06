use std::{env, io::Write, path::Path};

use anyhow::{Context, Result, bail, ensure};
use async_openai::{Client, config::OpenAIConfig};
use tauri_agent_app_lib::{
    api_config::ApiConfig,
    gaia::{dataset::load_gaia_level1, evaluate::evaluate_single_gaia},
};

fn main() -> Result<()> {
    // Load environment variables before starting Tokio's worker threads.
    let env_path = Path::new(env!("CARGO_MANIFEST_DIR")).join(".env");
    if env_path.exists() {
        dotenvy::from_path(&env_path).context("Cannot read src-tauri/.env.")?;
    }
    let config = ApiConfig {
        base_url: env::var("OPENAI_BASE_URL")
            .unwrap_or_else(|_| "https://api.openai.com/v1".into()),
        api_key: env::var("OPENAI_API_KEY").unwrap_or_default(),
        system_prompt: String::new(),
    };
    let model = env::var("OPENAI_MODEL")
        .context("Set OPENAI_MODEL in the environment or src-tauri/.env.")?;
    let model = model.trim();
    ensure!(!model.is_empty(), "Model ID must not be empty.");
    let client = config.create_client().map_err(anyhow::Error::msg)?;

    let mut limit = None;
    let mut args = env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            // Cargo adds this flag for harness-free benchmarks.
            "--bench" => {}
            "--limit" => {
                let value: usize = args
                    .next()
                    .context("--limit requires a positive integer.")?
                    .parse()?;
                ensure!(value > 0, "--limit must be greater than 0.");
                limit = Some(value);
            }
            _ => bail!("Unknown argument: {arg}. Use --limit N to limit the number of questions."),
        }
    }

    tokio::runtime::Runtime::new()?.block_on(run(&client, &config, model, limit))
}

async fn run(
    client: &Client<OpenAIConfig>,
    config: &ApiConfig,
    model: &str,
    limit: Option<usize>,
) -> Result<()> {
    let mut problems = load_gaia_level1().await?;
    if let Some(limit) = limit {
        problems.truncate(limit);
    }
    ensure!(!problems.is_empty(), "GAIA Level 1 dataset is empty.");

    let total = problems.len();
    let mut correct = 0;
    let mut unsolvable = 0;
    let mut errors = 0;
    let stdout = std::io::stdout();
    let mut output = stdout.lock();
    writeln!(output, "GAIA Level 1 | Model: {model} | Questions: {total}")?;
    output.flush()?;
    for (index, problem) in problems.into_iter().enumerate() {
        let result = evaluate_single_gaia(client, config, model, problem).await;
        correct += usize::from(result.correct);
        unsolvable += usize::from(result.is_solvable == Some(false));
        errors += usize::from(result.error.is_some());
        write!(output, "[{}/{}] ", index + 1, total)?;
        if let Some(error) = result.error.as_deref() {
            writeln!(output, "Error | {error:?}")?;
        } else if result.is_solvable == Some(false) {
            writeln!(
                output,
                "Unsolvable | {:?}",
                result
                    .unsolvable_reason
                    .as_deref()
                    .unwrap_or("No reason provided")
            )?;
        } else if result.correct {
            writeln!(
                output,
                "Correct | Answer: {:?}",
                result.prediction.as_deref().unwrap_or("")
            )?;
        } else {
            writeln!(
                output,
                "Incorrect | Prediction: {:?} | Expected: {:?}",
                result.prediction.as_deref().unwrap_or(""),
                result.answer
            )?;
        }
        output.flush()?;
    }

    writeln!(
        output,
        "Completed: {total} | Correct: {correct} | Incorrect: {} | Unsolvable: {unsolvable} | Errors: {errors} | Accuracy: {:.2}%",
        total - correct - unsolvable - errors,
        correct as f64 / total as f64 * 100.0
    )?;
    Ok(())
}
