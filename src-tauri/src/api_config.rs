use async_openai::config::OpenAIConfig;
use async_openai::types::chat::{
    ChatCompletionRequestMessage, ChatCompletionRequestSystemMessage,
    ChatCompletionRequestUserMessage,
};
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
    pub(crate) fn chat_messages(&self, message: &str) -> Vec<ChatCompletionRequestMessage> {
        let mut messages = Vec::with_capacity(2);
        let system_prompt = self.system_prompt.trim();
        if !system_prompt.is_empty() {
            messages.push(ChatCompletionRequestSystemMessage::from(system_prompt).into());
        }
        messages.push(ChatCompletionRequestUserMessage::from(message).into());
        messages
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
        assert_eq!(
            sdk.url("/chat/completions"),
            "http://localhost:11434/v1/chat/completions"
        );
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
            assert_eq!(
                serde_json::to_value(config.chat_messages("你好")).unwrap(),
                serde_json::json!([{ "role": "user", "content": "你好" }])
            );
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
