use anyhow::ensure;
use async_openai::Client;
use async_openai::config::OpenAIConfig;
use async_openai::types::responses::{CreateResponseArgs, InputParam};
use url::Url;

mod model_constants {
    include!(env!("TAURI_AGENT_MODEL_CONSTANTS"));

    pub(super) fn config() -> super::ApiConfig {
        super::ApiConfig {
            base_url: OPENAI_BASE_URL.into(),
            api_key: OPENAI_API_KEY.into(),
            system_prompt: "你是一位专业、友好的 AI 助手。请使用中文清晰、准确地回答用户的问题。"
                .into(),
        }
    }
}

#[derive(Clone)]
pub struct ApiConfig {
    pub base_url: String,
    pub api_key: String,
    pub system_prompt: String,
}

impl ApiConfig {
    pub(crate) fn for_desktop() -> Self {
        model_constants::config()
    }

    pub fn create_client(&self) -> Result<Client<OpenAIConfig>, String> {
        self.to_openai_config().map(Client::with_config)
    }

    pub(crate) fn response_request(
        &self,
        model: &str,
        input: impl Into<InputParam>,
    ) -> anyhow::Result<CreateResponseArgs> {
        let model = model.trim();
        ensure!(!model.is_empty(), "Model ID must not be empty.");
        let mut request = CreateResponseArgs::default();
        request.model(model).input(input).store(false);
        let system_prompt = self.system_prompt.trim();
        if !system_prompt.is_empty() {
            request.instructions(system_prompt);
        }
        Ok(request)
    }

    pub fn to_openai_config(&self) -> Result<OpenAIConfig, String> {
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
    fn normalizes_api_base_for_keyless_services() {
        let config = ApiConfig {
            base_url: " http://localhost:11434/v1/// ".into(),
            api_key: String::new(),
            system_prompt: String::new(),
        };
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
                system_prompt: system_prompt.into(),
            };
            let request = config
                .response_request(" local-model ", "你好")
                .unwrap()
                .build()
                .unwrap();
            assert_eq!(request.model.as_deref(), Some("local-model"));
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
                system_prompt: String::new(),
            };
            assert!(config.to_openai_config().is_err());
        }
        for api_key in ["secret-key\ninjected", "密钥"] {
            let config = ApiConfig {
                base_url: "https://example.com/v1".into(),
                api_key: api_key.into(),
                system_prompt: String::new(),
            };
            let error = config.to_openai_config().unwrap_err();
            assert!(!error.contains(api_key));
        }
    }
}
