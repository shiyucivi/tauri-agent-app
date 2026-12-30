use super::models::Identity;
use anyhow::{Result, ensure};
use reqwest::{Method, RequestBuilder, StatusCode};
use serde::de::DeserializeOwned;
use std::sync::{Arc, Mutex};
use uuid::Uuid;

/// One account per window. Clones used by running tasks share the latest verified token.
#[derive(Clone)]
pub(crate) struct DatabaseClient {
    http: reqwest::Client,
    base: String,
    user_id: Uuid,
    token: Arc<Mutex<String>>,
}

impl DatabaseClient {
    pub(crate) fn new(base: &str, user_id: Uuid, token: String) -> Result<Self> {
        let url = url::Url::parse(base)?;
        let origin = url.origin().ascii_serialization();
        ensure!(url.as_str() == format!("{origin}/"));
        ensure!(
            url.scheme() == "https"
                || (url.scheme() == "http"
                    && matches!(url.host_str(), Some("localhost" | "127.0.0.1" | "[::1]")))
        );
        Ok(Self {
            http: reqwest::Client::builder()
                .redirect(reqwest::redirect::Policy::none())
                .timeout(std::time::Duration::from_secs(60))
                .build()?,
            base: format!("{origin}/api"),
            user_id,
            token: Arc::new(Mutex::new(token)),
        })
    }

    pub(super) fn check_account(&self, id: Uuid) -> Result<()> {
        ensure!(id == self.user_id, "account changed");
        Ok(())
    }

    fn request_with_token(&self, method: Method, path: &str, token: &str) -> RequestBuilder {
        self.http
            .request(method, format!("{}/{path}", self.base))
            .bearer_auth(token)
    }

    pub(super) fn request(&self, method: Method, path: &str) -> RequestBuilder {
        self.request_with_token(method, path, &self.token.lock().unwrap())
    }

    async fn read_json<T: DeserializeOwned>(request: RequestBuilder) -> Result<T> {
        let response = request.send().await?;
        ensure!(response.status() == StatusCode::OK);
        Ok(response.json().await?)
    }

    pub(super) async fn get<T: DeserializeOwned>(&self, path: &str) -> Result<T> {
        Self::read_json(self.request(Method::GET, path)).await
    }

    pub(crate) async fn update_access_token(&self, token: String) -> Result<()> {
        let request = self.request_with_token(Method::GET, "auth/me", &token);
        let identity: Identity = Self::read_json(request).await?;
        self.check_account(identity.id)?;
        *self.token.lock().unwrap() = token;
        Ok(())
    }
}
