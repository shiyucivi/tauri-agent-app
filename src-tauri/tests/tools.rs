use serde_json::json;
use tauri_agent_app_lib::tools::{
    ResponsesTool, Tool, ToolCall, ToolError, ToolRegistry,
    calculator::Calculator,
    filesystem::{MAX_TEXT_BYTES, TextReader, TextWriter},
};

#[test]
fn displayed_arguments_exclude_raw_content_and_unknown_fields() {
    let mut registry = ToolRegistry::new();
    registry.register(Calculator).unwrap();
    registry
        .register(TextReader::new("private-input.txt"))
        .unwrap();
    registry
        .register(TextWriter::new("private-output.txt"))
        .unwrap();
    let display = |name: &str, args: &str| {
        registry.display_arguments(&ToolCall {
            name: name.into(),
            call_id: "id".into(),
            arguments: args.into(),
        })
    };
    assert_eq!(
        display(
            "calculator",
            r#"{"operator":"divide","arg1":-1.5,"arg2":0,"secret":"private"}"#
        ),
        Some(json!({"operator":"divide","arg1":-1.5,"arg2":0}))
    );
    assert_eq!(display("calculator", "{"), None);
    assert_eq!(display("unknown", r#"{"secret":"private"}"#), None);
    assert_eq!(
        display("text_reader", r#"{"path":"source.txt"}"#),
        Some(json!({"path":"source.txt"}))
    );
    assert_eq!(
        display(
            "text_writer",
            r#"{"path":"result.txt","content":"private"}"#
        ),
        Some(json!({"path":"result.txt"}))
    );
    assert_eq!(
        display("text_writer", r#"{"path":"private-output.txt"}"#),
        None
    );
}

#[test]
fn responses_definitions_match_each_concrete_tool_and_omit_local_paths() {
    let reader = TextReader::new("private-input.txt");
    let writer = TextWriter::new("private-output.txt");
    let expected = vec![
        Calculator.responses_tool(),
        reader.responses_tool(),
        writer.responses_tool(),
    ];
    let mut registry = ToolRegistry::new();
    registry.register(writer).unwrap();
    registry.register(reader).unwrap();
    registry.register(Calculator).unwrap();

    let tools = registry.responses_tools();
    assert_eq!(tools, expected);
    for (api, definition) in tools.iter().zip(registry.definitions()) {
        let tool = registry.get(&definition.name).unwrap();
        assert_eq!(&tool.responses_tool(), api);
        assert_eq!(tool.definition().name, definition.name);
        let value = serde_json::to_value(api).unwrap();
        assert_eq!(
            value,
            json!({
                "type": "function",
                "name": definition.name,
                "description": definition.description,
                "parameters": definition.parameters,
            })
        );
        assert!(!value.to_string().contains("private-"));
    }
}

#[tokio::test]
async fn registry_orders_tools_and_returns_failures_to_the_model() {
    let mut registry = ToolRegistry::new();
    registry.register(TextReader::new("unused.txt")).unwrap();
    registry.register(Calculator).unwrap();
    assert!(matches!(
        registry.register(Calculator),
        Err(ToolError::Duplicate)
    ));
    let names: Vec<_> = registry
        .definitions()
        .into_iter()
        .map(|def| def.name)
        .collect();
    assert_eq!(names, ["calculator", "text_reader"]);
    for (name, args, message) in [
        ("missing", "{}", "Unknown tool"),
        ("calculator", "{", "Invalid arguments"),
        ("calculator", r#"["add",2,3]"#, "Invalid arguments"),
        (
            "calculator",
            r#"{"operator":"add","arg1":2}"#,
            "Invalid arguments",
        ),
        (
            "calculator",
            r#"{"operator":"add","arg1":2,"arg2":3,"extra":0}"#,
            "Invalid arguments",
        ),
        (
            "calculator",
            r#"{"operator":"unknown","arg1":2,"arg2":3}"#,
            "Invalid arguments",
        ),
        (
            "calculator",
            r#"{"operator":"divide","arg1":2,"arg2":0}"#,
            "divide by zero",
        ),
        (
            "calculator",
            r#"{"operator":"multiply","arg1":1e308,"arg2":2}"#,
            "Non-finite",
        ),
    ] {
        let call = ToolCall {
            name: name.into(),
            call_id: "id".into(),
            arguments: args.into(),
        };
        let output = registry.execute(call).await;
        assert_eq!(output.call_id, "id");
        assert!(!output.result.success);
        assert!(output.result.message.unwrap().contains(message));
        assert!(output.result.data.is_null());
    }
}

#[tokio::test]
async fn file_permissions_use_exact_aliases_and_never_overwrite() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("private-source");
    let destination = dir.path().join("private-target");
    std::fs::write(&source, "hello").unwrap();
    let reader = TextReader::new(&source);
    let writer = TextWriter::new(&destination);
    for name in ["../source.txt", "another.txt", source.to_str().unwrap()] {
        assert!(matches!(
            reader.execute(json!({"path": name})).await,
            Err(ToolError::AccessDenied)
        ));
        assert!(matches!(
            writer.execute(json!({"path": name, "content":"x"})).await,
            Err(ToolError::AccessDenied)
        ));
    }
    assert!(!destination.exists());
    let input = reader.execute(json!({"path": "source.txt"})).await.unwrap();
    assert_eq!(
        input.data,
        json!({"path": "source.txt", "content": "hello"})
    );
    let output = writer
        .execute(json!({"path": "result.txt", "content":"你好"}))
        .await
        .unwrap();
    assert_eq!(output.data, json!({"path":"result.txt", "bytes":6}));
    assert!(
        writer
            .execute(json!({"path": "result.txt", "content":"replace"}))
            .await
            .is_err()
    );
    assert_eq!(std::fs::read_to_string(destination).unwrap(), "你好");
    assert_eq!(std::fs::read_to_string(source).unwrap(), "hello");
}

#[tokio::test]
async fn files_are_limited_in_bytes_and_must_be_utf8() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("in");
    let destination = dir.path().join("out");
    let reader = TextReader::new(&source);
    let writer = TextWriter::new(&destination);
    for bytes in [vec![0xff], vec![b'a'; MAX_TEXT_BYTES + 1]] {
        std::fs::write(&source, bytes).unwrap();
        assert!(reader.execute(json!({"path":"source.txt"})).await.is_err());
    }
    assert!(
        writer
            .execute(json!({"path":"result.txt","content":"好".repeat(MAX_TEXT_BYTES / 3 + 1)}))
            .await
            .is_err()
    );
    assert!(!destination.exists());
    let text = "a".repeat(MAX_TEXT_BYTES);
    std::fs::write(&source, &text).unwrap();
    assert_eq!(
        reader
            .execute(json!({"path":"source.txt"}))
            .await
            .unwrap()
            .data["content"],
        text
    );
    writer
        .execute(json!({"path":"result.txt","content":text}))
        .await
        .unwrap();
    assert_eq!(std::fs::read_to_string(destination).unwrap(), text);
}
