use thiserror::Error;

#[derive(serde::Serialize)]
pub struct Exchange {
    pub user: String,
    pub assistant: String,
}

#[derive(Debug, Error, PartialEq, Eq)]
pub enum SessionError {
    #[error("对话不存在或已删除。")]
    NotFound,
    #[error("当前对话正在回复，请等待完成或先停止。")]
    Busy,
}
