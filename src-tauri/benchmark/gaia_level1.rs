use std::{env, io::Write, path::Path};

use anyhow::{Context, Result, bail, ensure};
use serde_json::json;
use tauri_agent_app_lib::{
    api_config::ApiConfig,
    gaia::{dataset::load_gaia_level1, evaluate::evaluate_single_gaia},
};

fn main() -> Result<()> {
    // Load environment variables before starting Tokio's worker threads.
    let env_path = Path::new(env!("CARGO_MANIFEST_DIR")).join(".env");
    if env_path.exists() {
        dotenvy::from_path(&env_path).context("无法读取 src-tauri/.env 配置。")?;
    }
    let config = ApiConfig {
        base_url: env::var("OPENAI_BASE_URL")
            .unwrap_or_else(|_| "https://api.openai.com/v1".into()),
        api_key: env::var("OPENAI_API_KEY").unwrap_or_default(),
        model: env::var("OPENAI_MODEL")
            .context("请在环境变量或 src-tauri/.env 中设置 OPENAI_MODEL。")?,
        system_prompt: String::new(),
    };
    config.to_openai_config().map_err(anyhow::Error::msg)?;

    let mut limit = None;
    let mut args = env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            // Cargo adds this flag for harness-free benchmarks.
            "--bench" => {}
            "--limit" => {
                let value: usize = args.next().context("--limit 需要正整数。")?.parse()?;
                ensure!(value > 0, "--limit 必须大于 0。");
                limit = Some(value);
            }
            _ => bail!("未知参数：{arg}；可使用 --limit N 限制测试题数。"),
        }
    }

    tokio::runtime::Runtime::new()?.block_on(run(config, limit))
}

async fn run(config: ApiConfig, limit: Option<usize>) -> Result<()> {
    let mut problems = load_gaia_level1().await?;
    if let Some(limit) = limit {
        problems.truncate(limit);
    }
    ensure!(!problems.is_empty(), "GAIA Level 1 数据集为空。");

    let total = problems.len();
    let mut correct = 0;
    let mut unsolvable = 0;
    let mut errors = 0;
    let stdout = std::io::stdout();
    let mut output = stdout.lock();
    for (index, problem) in problems.into_iter().enumerate() {
        eprintln!("GAIA Level 1 [{}/{}] {}", index + 1, total, problem.task_id);
        let result = evaluate_single_gaia(config.clone(), problem).await;
        correct += usize::from(result.correct);
        unsolvable += usize::from(result.is_solvable == Some(false));
        errors += usize::from(result.error.is_some());
        writeln!(output, "{}", serde_json::to_string(&result)?)?;
        output.flush()?;
    }

    writeln!(
        output,
        "{}",
        json!({
            "summary": {
                "model": config.model.trim(),
                "total": total,
                "correct": correct,
                "incorrect": total - correct - unsolvable - errors,
                "unsolvable": unsolvable,
                "errors": errors,
                "accuracy": correct as f64 / total as f64,
            }
        })
    )?;
    Ok(())
}
