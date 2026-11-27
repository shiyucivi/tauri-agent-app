use async_openai::config::OpenAIConfig;
use serde::Deserialize;
use url::Url;

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ApiConfig {
    pub base_url: String,
    #[serde(default)]
    pub api_key: String,
    pub model: String,
}

impl ApiConfig {
    pub fn to_openai_config(&self) -> Result<OpenAIConfig, String> {
        if self.model.trim().is_empty() {
            return Err("模型 ID 不能为空。".into());
        }
        let url = Url::parse(self.base_url.trim()).map_err(|_| "API 地址无效。")?;
        if !matches!(url.scheme(), "http" | "https")
            || url.host_str().is_none()
            || !url.username().is_empty()
            || url.password().is_some()
            || url.query().is_some()
            || url.fragment().is_some()
        {
            return Err("API 地址须为不含账号、密码、查询参数或片段的 HTTP/HTTPS 根地址。".into());
        }
        let api_key = self.api_key.trim();
        if !api_key.bytes().all(|byte| (0x20..=0x7e).contains(&byte)) {
            return Err("API Key 包含无效字符。".into());
        }
        Ok(OpenAIConfig::new()
            .with_api_base(url.as_str().trim_end_matches('/'))
            .with_api_key(api_key)
            .with_org_id("")
            .with_project_id(""))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use async_openai::config::Config;

    #[test]
    fn accepts_frontend_config_and_normalizes_api_base() {
        let config: ApiConfig = serde_json::from_value(serde_json::json!({
            "baseUrl": " http://localhost:11434/v1/// ",
            "apiKey": "",
            "model": "local-model",
            "id": "frontend-only",
            "name": "本地模型"
        }))
        .unwrap();
        let sdk = config.to_openai_config().unwrap();
        assert_eq!(sdk.api_base(), "http://localhost:11434/v1");
        assert_eq!(
            sdk.url("/chat/completions"),
            "http://localhost:11434/v1/chat/completions"
        );
        assert_eq!(sdk.headers()["authorization"], "Bearer ");
    }

    #[test]
    fn rejects_invalid_config_without_exposing_key() {
        for base_url in [
            "",
            "bad-url",
            "ftp://example.com",
            "https://user:pass@example.com/v1",
            "https://example.com/v1?key=secret",
            "https://example.com/v1#fragment",
        ] {
            let config = ApiConfig {
                base_url: base_url.into(),
                api_key: "secret-key".into(),
                model: "model".into(),
            };
            assert!(config.to_openai_config().is_err());
        }
        for (model, api_key) in [
            (" ", "secret-key"),
            ("model", "secret-key\ninjected"),
            ("model", "密钥"),
        ] {
            let config = ApiConfig {
                base_url: "https://example.com/v1".into(),
                api_key: api_key.into(),
                model: model.into(),
            };
            let error = config.to_openai_config().unwrap_err();
            assert!(!error.contains(api_key));
        }
    }
}
