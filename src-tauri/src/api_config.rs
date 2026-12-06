use async_openai::config::OpenAIConfig;
use async_openai::types::responses::{CreateResponseArgs, InputParam};
use serde::Deserialize;
use url::Url;

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ApiConfig {
    pub base_url: String,
    #[serde(default)]
    pub api_key: String,
    pub model: String,
    #[serde(default)]
    pub system_prompt: String,
}

impl ApiConfig {
    pub(crate) fn response_request(&self, input: impl Into<InputParam>) -> CreateResponseArgs {
        let mut request = CreateResponseArgs::default();
        request.model(self.model.trim()).input(input).store(false);
        let system_prompt = self.system_prompt.trim();
        if !system_prompt.is_empty() {
            request.instructions(system_prompt);
        }
        request
    }

    pub fn to_openai_config(&self) -> Result<OpenAIConfig, String> {
        if self.model.trim().is_empty() {
            return Err("Model ID must not be empty.".into());
        }
        let url = Url::parse(self.base_url.trim()).map_err(|_| "Invalid API URL.")?;
        if !matches!(url.scheme(), "http" | "https")
            || url.host_str().is_none()
            || !url.username().is_empty()
            || url.password().is_some()
            || url.query().is_some()
            || url.fragment().is_some()
        {
            return Err("API URL must be an HTTP/HTTPS base URL without credentials, query parameters, or fragments.".into());
        }
        let api_key = self.api_key.trim();
        if !api_key.bytes().all(|byte| (0x20..=0x7e).contains(&byte)) {
            return Err("API key contains invalid characters.".into());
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
        assert!(config.system_prompt.is_empty());
        let sdk = config.to_openai_config().unwrap();
        assert_eq!(sdk.api_base(), "http://localhost:11434/v1");
        assert_eq!(sdk.url("/responses"), "http://localhost:11434/v1/responses");
        assert_eq!(sdk.headers()["authorization"], "Bearer ");
    }

    #[test]
    fn omits_empty_or_whitespace_system_prompts() {
        for system_prompt in ["", " \n\t "] {
            let config = ApiConfig {
                base_url: "http://localhost:11434/v1".into(),
                api_key: String::new(),
                model: "local-model".into(),
                system_prompt: system_prompt.into(),
            };
            let request = config.response_request("你好").build().unwrap();
            assert!(request.instructions.is_none());
            assert_eq!(serde_json::to_value(request.input).unwrap(), "你好");
            assert_eq!(request.store, Some(false));
        }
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
                system_prompt: String::new(),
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
                system_prompt: String::new(),
            };
            let error = config.to_openai_config().unwrap_err();
            assert!(!error.contains(api_key));
        }
    }
}
