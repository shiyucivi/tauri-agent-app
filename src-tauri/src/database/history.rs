use super::{
    DatabaseClient,
    models::{AppendExchange, Conversation, SessionInfo, SessionList},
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
                && chat.exchange_count == chat.exchanges.len()
                && chat
                    .exchanges
                    .iter()
                    .enumerate()
                    .all(|(i, pair)| pair.position == i),
            "incomplete history"
        );
        chat.summary = chat.summary.filter(|s| {
            s.covered > 0 && s.covered <= chat.exchange_count && !s.text.trim().is_empty()
        });
        Ok(chat)
    }

    pub(crate) async fn append_exchange(
        &self,
        id: Uuid,
        exchange: AppendExchange<'_>,
    ) -> Result<(), &'static str> {
        const UNKNOWN: &str = "无法确认云端保存结果，请检查网络并重新登录查看历史。";
        let response = self
            .request(Method::POST, &format!("sessions/{id}/exchanges"))
            .json(&exchange)
            .send()
            .await
            .map_err(|_| UNKNOWN)?;
        match response.status() {
            StatusCode::NO_CONTENT => Ok(()),
            StatusCode::CONFLICT => {
                Err("云端对话已更新或已删除，本次问答未保存。请重新登录加载最新记录。")
            }
            StatusCode::PAYLOAD_TOO_LARGE => Err("本次问答内容过大，未能保存。"),
            StatusCode::UNAUTHORIZED => Err("登录已失效，本次问答未保存，请重新登录。"),
            StatusCode::BAD_REQUEST => Err("本次问答格式无效，未能保存。"),
            StatusCode::TOO_MANY_REQUESTS => Err("请求过于频繁，本次问答未保存。"),
            _ => Err(UNKNOWN),
        }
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
