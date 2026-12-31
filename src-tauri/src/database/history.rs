use super::{
    DatabaseClient,
    models::{Conversation, RunStatus, SessionInfo, SessionList},
};
use anyhow::{Result, ensure};
use reqwest::{Method, StatusCode};
use uuid::Uuid;

impl DatabaseClient {
    pub(crate) async fn list_sessions(&self) -> Result<Vec<SessionInfo>> {
        let listing: SessionList = self.get("sessions").await?;
        self.check_account(listing.user_id)?;
        Ok(listing.sessions)
    }

    pub(crate) async fn load_session(&self, id: Uuid) -> Result<Conversation> {
        let mut chat: Conversation = self.get(&format!("sessions/{id}")).await?;
        ensure!(
            chat.exchange_count > 0
                && chat.revision >= chat.exchange_count as u64
                && chat.revision < i64::MAX as u64
                && chat.exchange_count == chat.exchanges.len()
                && chat
                    .exchanges
                    .iter()
                    .enumerate()
                    .all(|(i, item)| item.position == i
                        && match item.status {
                            RunStatus::Succeeded =>
                                item.assistant
                                    .as_ref()
                                    .is_some_and(|a| !a.trim().is_empty())
                                    && item.error_code.is_none(),
                            RunStatus::Failed =>
                                item.assistant.is_none() && item.error_code.is_some(),
                            RunStatus::Cancelled =>
                                item.assistant.is_none() && item.error_code.is_none(),
                        }),
            "incomplete history"
        );
        let successful = chat
            .exchanges
            .iter()
            .filter(|item| item.status == RunStatus::Succeeded)
            .count();
        chat.summary = chat
            .summary
            .filter(|s| s.covered > 0 && s.covered <= successful && !s.text.trim().is_empty());
        Ok(chat)
    }

    pub(crate) async fn delete_session(&self, id: Uuid) -> Result<bool> {
        let response = self
            .request(Method::DELETE, &format!("sessions/{id}"))
            .send()
            .await?;
        match response.status() {
            StatusCode::NO_CONTENT => Ok(true),
            StatusCode::NOT_FOUND => Ok(false),
            _ => anyhow::bail!("session deletion failed"),
        }
    }
}
