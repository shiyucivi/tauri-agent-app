use super::{
    CommitRun, DatabaseClient, EventPage, RunDetail, RunInfo, RunStatus,
    models::{RunReceipt, Selection},
};
use reqwest::{Method, StatusCode};
use uuid::Uuid;

const UNKNOWN: &str = "无法确认云端保存结果，请检查网络并重新登录查看历史。";

impl DatabaseClient {
    pub(crate) async fn list_runs(&self, exchange: Uuid) -> anyhow::Result<Vec<RunInfo>> {
        self.get(&format!("exchanges/{exchange}/runs")).await
    }

    pub(crate) async fn load_run(&self, id: Uuid) -> anyhow::Result<RunDetail> {
        let detail: RunDetail = self.get(&format!("runs/{id}")).await?;
        anyhow::ensure!(detail.run.run_id == id);
        Ok(detail)
    }

    pub(crate) async fn run_events(&self, id: Uuid, cursor: i32) -> anyhow::Result<EventPage> {
        anyhow::ensure!(cursor >= 0);
        let page: EventPage = self
            .get(&format!("runs/{id}/events?cursor={cursor}"))
            .await?;
        anyhow::ensure!(page.run_id == id && page.next_cursor.is_none_or(|c| c > cursor));
        Ok(page)
    }

    pub(crate) async fn commit_run(
        &self,
        id: Uuid,
        position: usize,
        run: &CommitRun<'_>,
    ) -> Result<RunReceipt, &'static str> {
        // Retry only the exact terminal write, never generation or tool execution.
        let mut retried = false;
        loop {
            let response = self
                .request(Method::POST, &format!("sessions/{id}/runs"))
                .json(run)
                .send()
                .await;
            let response = match response {
                Err(e) if !retried && (e.is_timeout() || e.is_request()) => {
                    retried = true;
                    continue;
                }
                Ok(response) => response,
                Err(_) => return Err(UNKNOWN),
            };
            return match response.status() {
                StatusCode::OK => {
                    let ack: RunReceipt = response.json().await.map_err(|_| UNKNOWN)?;
                    if ack.run_id != run.run_id
                        || run.exchange_id.is_some_and(|id| id != ack.exchange_id)
                        || ack.exchange_id.is_nil()
                        || ack.position != position
                        || ack.revision != run.expected_revision + 1
                    {
                        return Err(UNKNOWN);
                    }
                    Ok(ack)
                }
                StatusCode::CONFLICT => {
                    Err("云端对话已更新或已删除，本次执行未保存。请重新登录加载最新记录。")
                }
                StatusCode::PAYLOAD_TOO_LARGE => Err("执行记录过大，未能保存。"),
                StatusCode::UNAUTHORIZED => Err("登录已失效，本次执行未保存，请重新登录。"),
                StatusCode::BAD_REQUEST => Err("执行记录格式无效，未能保存。"),
                StatusCode::TOO_MANY_REQUESTS => Err("请求过于频繁，本次执行未保存。"),
                StatusCode::BAD_GATEWAY
                | StatusCode::GATEWAY_TIMEOUT
                | StatusCode::SERVICE_UNAVAILABLE
                    if !retried =>
                {
                    retried = true;
                    continue;
                }
                _ => Err(UNKNOWN),
            };
        }
    }

    pub(crate) async fn select_run(
        &self,
        session: Uuid,
        exchange: Uuid,
        run_id: Uuid,
        revision: u64,
        position: usize,
    ) -> Result<Selection, &'static str> {
        let path = format!("sessions/{session}/exchanges/{exchange}/selected-run");
        let body = serde_json::json!({"runId":run_id,"expectedRevision":revision});
        let response = self
            .request(Method::PUT, &path)
            .json(&body)
            .send()
            .await
            .map_err(|_| UNKNOWN)?;
        match response.status() {
            StatusCode::CONFLICT => return Err("版本已变化或不是最后一条回答，请重新加载对话。"),
            StatusCode::UNAUTHORIZED => return Err("登录已失效，请重新登录。"),
            StatusCode::OK => {}
            _ => return Err(UNKNOWN),
        }
        let result: Selection = response.json().await.map_err(|_| UNKNOWN)?;
        let item = &result.exchange;
        if result.revision != revision + 1
            || item.position != position
            || item.exchange_id != exchange
            || item.run_id != run_id
            || item.status != RunStatus::Succeeded
            || item.assistant.as_ref().is_none_or(|s| s.trim().is_empty())
            || !item
                .versions
                .iter()
                .any(|v| v.run_id == run_id && v.model == item.model)
        {
            return Err(UNKNOWN);
        }
        Ok(result)
    }
}
