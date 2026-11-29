use crate::gaia::models::{GaiaRow, HfResponse};
use std::time::Duration;

use anyhow::{Context, Result, bail, ensure};

pub async fn load_gaia_level1() -> Result<Vec<GaiaRow>> {
    let token = std::env::var("HF_TOKEN")
        .context("请设置 HF_TOKEN，并确认该账号已获得 gaia-benchmark/GAIA 数据集访问权限。")?;
    ensure!(!token.trim().is_empty(), "HF_TOKEN 不能为空。");
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(60))
        .build()?;
    let response = client
        .get("https://datasets-server.huggingface.co/rows")
        .query(&[
            ("dataset", "gaia-benchmark/GAIA"),
            ("config", "2023_level1"),
            ("split", "validation"),
            ("offset", "0"),
            ("length", "100"),
        ])
        .bearer_auth(token.trim())
        .send()
        .await
        .map_err(|error| {
            let message = if error.is_timeout() {
                "读取 GAIA 数据集超时（60 秒），请检查网络和代理。"
            } else if error.is_connect() {
                "无法连接 GAIA 数据集服务，请检查 DNS、TLS、网络和代理。"
            } else {
                "发送 GAIA 数据集请求失败。"
            };
            anyhow::Error::new(error).context(message)
        })?;

    let status = response.status();
    if !status.is_success() {
        let hint = match status.as_u16() {
            401 | 403 => {
                "请检查 HF_TOKEN 是否有效、对应账号是否已获 GAIA 访问权限，以及令牌是否允许访问该数据集"
            }
            404 => "请检查数据集、config 和 split 是否存在，以及当前账号是否有访问权限",
            429 => "Hugging Face 请求限流，请稍后重试",
            500..=599 => "Hugging Face 服务或中间代理返回错误，请稍后重试并检查代理",
            _ => "数据集服务拒绝了请求，请查看服务端信息",
        };
        // Only include the API's error field, never an arbitrary HTML response or token.
        let detail = response
            .json::<serde_json::Value>()
            .await
            .ok()
            .and_then(|body| {
                body.get("error")
                    .and_then(|value| value.as_str())
                    .map(str::to_owned)
            })
            .map(|message| {
                message
                    .replace(token.trim(), "[REDACTED]")
                    .chars()
                    .take(500)
                    .collect::<String>()
            })
            .unwrap_or_else(|| "未返回 JSON 错误说明".into());
        bail!(
            "无法读取 GAIA 数据集（HTTP {}）：{hint}。服务端信息：{detail}",
            status.as_u16()
        );
    }

    let response = response
        .json::<HfResponse>()
        .await
        .context("GAIA 数据集响应无法解析为预期的 JSON 格式。")?;
    Ok(response.rows.into_iter().map(|r| r.row).collect())
}
