use crate::gaia::models::{GaiaRow, HfResponse};
use std::time::Duration;

use anyhow::{Result, anyhow, bail, ensure};

pub async fn load_gaia_level1() -> Result<Vec<GaiaRow>> {
    let token = std::env::var("HF_TOKEN").map_err(|_| anyhow!("HF_TOKEN is not set."))?;
    ensure!(!token.trim().is_empty(), "HF_TOKEN must not be empty.");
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
                "GAIA request timed out (60s)."
            } else if error.is_connect() {
                "GAIA connection failed. Check the network or proxy."
            } else {
                "GAIA request failed."
            };
            anyhow!(message)
        })?;

    let status = response.status();
    if !status.is_success() {
        let hint = match status.as_u16() {
            401 | 403 => "Invalid token or access denied",
            404 => "Dataset not found or access denied",
            429 => "Rate limited. Retry later",
            500..=599 => "Service error. Retry later",
            _ => "Request rejected",
        };
        bail!("GAIA HTTP {}: {hint}.", status.as_u16());
    }

    let response = response
        .json::<HfResponse>()
        .await
        .map_err(|_| anyhow!("Failed to parse GAIA data."))?;
    Ok(response.rows.into_iter().map(|r| r.row).collect())
}
