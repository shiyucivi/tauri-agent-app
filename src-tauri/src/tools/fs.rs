use super::tool::ToolResult;
use super::tool::ResponsesTool;
use schemars::{JsonSchema, schema_for};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use tokio::fs::{File};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

pub struct TextReaderTool;

#[derive(Debug, JsonSchema, Deserialize, Serialize)]
pub struct TextReaderArgs {
    path: String,
}

#[async_trait::async_trait]
impl ResponsesTool for TextReaderTool {
    fn name(&self) -> &str {
        "text_reader"
    }
    fn description(&self) ->  &str {
        "Read text file to text by path"
    }
    fn parameters(&self) -> serde_json::Value {
        serde_json::to_value(schema_for!(TextReaderArgs))
            .expect("Failed to serialize TextReaderArgs schema")
    }
    
    async fn execute(&self, args_json: &str) -> anyhow::Result<ToolResult> {
        let args: TextReaderArgs = serde_json::from_str(args_json)?;
        let path = PathBuf::from(args.path);
        let mut file = File::open(&path).await?;
        let mut text: String = String::new();
        
        file.read_to_string(&mut text).await?;
        let result = serde_json::json!({
            "path": path.to_string_lossy().into_owned(),
            "context": text
        });
        Ok(ToolResult { success: true, message: None, data: result })
    }
}

pub struct TextWriterTool;
#[derive(Debug, JsonSchema, Deserialize, Serialize)]
pub struct TextWriterArgs {
    path: String,
    content: String
}
#[async_trait::async_trait]
impl ResponsesTool for TextWriterTool {
    fn name(&self) -> &str {
        "text_writer"
    }
    fn description(&self) ->  &str {
        "Writer text to text file by path"
    }
    fn parameters(&self) -> serde_json::Value {
        serde_json::to_value(schema_for!(TextWriterArgs))
            .expect("Failed to serialize TextWriteArgs schema")
    }
    
    async fn execute(&self, args_json: &str) -> anyhow::Result<ToolResult> {
        let args: TextWriterArgs = serde_json::from_str(args_json)?;
        let path = PathBuf::from(args.path);
        let mut file = File::open(&path).await?;
        let text: String = args.content;
        
        file.write_all(text.as_bytes()).await?;
        let result = serde_json::json!({
            "path": path.to_string_lossy().into_owned(),
            "context": text
        });
        Ok(ToolResult { success: true, message: None, data: result })
    }
}
