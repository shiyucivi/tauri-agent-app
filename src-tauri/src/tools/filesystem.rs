use super::{ResponsesTool, Tool, ToolDefinition, ToolError, ToolResult};
use schemars::{JsonSchema, schema_for};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{io::ErrorKind, path::PathBuf};
use tokio::{
    fs::{File, OpenOptions},
    io::{AsyncReadExt, AsyncWriteExt},
};

pub const MAX_TEXT_BYTES: usize = 64 * 1024;

/// Only the caller supplies a filesystem path. The model sees a fixed alias.
pub struct TextReader {
    source: PathBuf,
}

impl TextReader {
    pub fn new(source: impl Into<PathBuf>) -> Self {
        Self {
            source: source.into(),
        }
    }
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ReadArgs {
    #[schemars(extend("enum" = ["source.txt"]))]
    path: String,
}

impl ResponsesTool for TextReader {}

#[async_trait::async_trait]
impl Tool for TextReader {
    fn display_arguments(&self, arguments: &Value) -> Option<Value> {
        (arguments["path"] == "source.txt").then(|| json!({"path": "source.txt"}))
    }

    fn definition(&self) -> ToolDefinition {
        ToolDefinition {
            name: "text_reader".into(),
            description: "Read source.txt as UTF-8 text (at most 64 KiB)".into(),
            parameters: json!(schema_for!(ReadArgs)),
        }
    }

    async fn execute(&self, arguments: Value) -> Result<ToolResult, ToolError> {
        let args: ReadArgs =
            serde_json::from_value(arguments).map_err(|_| ToolError::InvalidArguments)?;
        if args.path != "source.txt" {
            return Err(ToolError::AccessDenied);
        }
        let file = File::open(&self.source)
            .await
            .map_err(|_| ToolError::Execution("Cannot open source file"))?;
        let mut bytes = Vec::new();
        file.take(MAX_TEXT_BYTES as u64 + 1)
            .read_to_end(&mut bytes)
            .await
            .map_err(|_| ToolError::Execution("Cannot read source file"))?;
        if bytes.len() > MAX_TEXT_BYTES {
            return Err(ToolError::Execution("Source exceeds 64 KiB"));
        }
        let content =
            String::from_utf8(bytes).map_err(|_| ToolError::Execution("Source is not UTF-8"))?;
        Ok(ToolResult::success(
            json!({"path": args.path, "content": content}),
        ))
    }
}

/// Can create only one specific destination. An existing destination is never opened for writing.
pub struct TextWriter {
    destination: PathBuf,
}

impl TextWriter {
    pub fn new(destination: impl Into<PathBuf>) -> Self {
        Self {
            destination: destination.into(),
        }
    }
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct WriteArgs {
    #[schemars(extend("enum" = ["result.txt"]))]
    path: String,
    content: String,
}

impl ResponsesTool for TextWriter {}

#[async_trait::async_trait]
impl Tool for TextWriter {
    fn display_arguments(&self, arguments: &Value) -> Option<Value> {
        (arguments["path"] == "result.txt").then(|| json!({"path": "result.txt"}))
    }

    fn definition(&self) -> ToolDefinition {
        ToolDefinition {
            name: "text_writer".into(),
            description:
                "Create result.txt once with UTF-8 text (at most 64 KiB). Cannot overwrite.".into(),
            parameters: json!(schema_for!(WriteArgs)),
        }
    }

    async fn execute(&self, arguments: Value) -> Result<ToolResult, ToolError> {
        let args: WriteArgs =
            serde_json::from_value(arguments).map_err(|_| ToolError::InvalidArguments)?;
        if args.path != "result.txt" {
            return Err(ToolError::AccessDenied);
        }
        if args.content.len() > MAX_TEXT_BYTES {
            return Err(ToolError::Execution("Output exceeds 64 KiB"));
        }
        let mut file = OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(&self.destination)
            .await
            .map_err(|error| match error.kind() {
                ErrorKind::AlreadyExists => ToolError::Execution("Destination already exists"),
                _ => ToolError::Execution("Cannot create destination"),
            })?;
        file.write_all(args.content.as_bytes())
            .await
            .map_err(|_| ToolError::Execution("Write failed"))?;
        file.flush()
            .await
            .map_err(|_| ToolError::Execution("Flush failed"))?;
        Ok(ToolResult::success(
            json!({"path": args.path, "bytes": args.content.len()}),
        ))
    }
}
