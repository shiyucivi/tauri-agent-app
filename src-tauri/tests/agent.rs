use serde_json::{Value, json};
use std::{
    future::pending,
    sync::{Arc, Mutex},
    time::Duration,
};
use tauri_agent_app_lib::{
    agent::{
        AgentConfig, AgentError, AgentEvent, AgentEventSink, AgentModel, AgentRequest,
        AgentRuntime, ModelEventSink, ModelRun, ModelTurn,
    },
    tools::{
        ResponsesTool, Tool, ToolCall, ToolDefinition, ToolError, ToolOutput, ToolRegistry,
        ToolResult, calculator::Calculator,
    },
};
use tokio_util::sync::CancellationToken;

#[derive(Default)]
struct Events(Mutex<Vec<AgentEvent>>);

impl AgentEventSink for Events {
    fn emit(&self, event: AgentEvent) {
        self.0.lock().unwrap().push(event);
    }
}

impl Events {
    fn finished(self) -> Vec<AgentEvent> {
        let events = self.0.into_inner().unwrap();
        assert!(matches!(
            events.first(),
            Some(AgentEvent::RunStarted { .. })
        ));
        let terminal = |event: &AgentEvent| {
            matches!(
                event,
                AgentEvent::RunCompleted { .. }
                    | AgentEvent::RunFailed { .. }
                    | AgentEvent::RunCancelled { .. }
            )
        };
        assert_eq!(events.iter().filter(|event| terminal(event)).count(), 1);
        assert!(terminal(events.last().unwrap()));
        events
    }
}

// A script can inspect the previous tool outputs. None simulates a stalled model.
type Script = fn(usize, Vec<ToolOutput>) -> Option<ModelTurn>;
struct MockModel(Script);
struct MockRun {
    script: Script,
    round: usize,
}

impl AgentModel for MockModel {
    fn start(
        &self,
        _: &AgentRequest,
        tools: &ToolRegistry,
        _: &[tauri_agent_app_lib::session::Exchange],
    ) -> Result<Box<dyn ModelRun>, AgentError> {
        assert_eq!(tools.definitions()[0].name, "calculator");
        Ok(Box::new(MockRun {
            script: self.0,
            round: 0,
        }))
    }
}

#[async_trait::async_trait]
impl ModelRun for MockRun {
    async fn next(
        &mut self,
        outputs: Vec<ToolOutput>,
        _: &dyn ModelEventSink,
    ) -> Result<ModelTurn, AgentError> {
        self.round += 1;
        match (self.script)(self.round, outputs) {
            Some(turn) => Ok(turn),
            None => pending().await,
        }
    }
}

fn request() -> AgentRequest {
    AgentRequest {
        model: "mock".into(),
        message: "compute".into(),
    }
}

fn runtime(script: Script, config: AgentConfig) -> AgentRuntime {
    let mut tools = ToolRegistry::new();
    tools.register(Calculator).unwrap();
    tools.register(WaitingTool).unwrap();
    AgentRuntime::new(Arc::new(MockModel(script)), tools, config)
}

fn calculate(id: &str, operator: &str, a: i32, b: i32) -> ToolCall {
    ToolCall {
        call_id: id.into(),
        name: "calculator".into(),
        arguments: json!({"operator": operator, "arg1": a, "arg2": b}).to_string(),
    }
}

fn turn(text: &str, tool_calls: Vec<ToolCall>) -> Option<ModelTurn> {
    Some(ModelTurn {
        text: Some(text.into()),
        tool_calls,
        usage: None,
        context: None,
    })
}

#[tokio::test]
async fn executes_in_order_recovers_and_finishes_at_the_limit() {
    let runtime = runtime(
        |round, outputs| match round {
            1 => {
                assert!(outputs.is_empty());
                turn(
                    "intermediate",
                    vec![calculate("a", "add", 2, 3), calculate("b", "divide", 6, 0)],
                )
            }
            2 => {
                assert_eq!(outputs.len(), 2);
                assert_eq!(outputs[0].call_id, "a");
                assert_eq!(outputs[0].result.data, json!(5.0));
                assert_eq!(outputs[1].call_id, "b");
                assert!(!outputs[1].result.success);
                turn("", vec![calculate("c", "divide", 6, 2)])
            }
            3 => {
                assert_eq!(outputs.len(), 1);
                assert_eq!(outputs[0].call_id, "c");
                assert_eq!(outputs[0].result.data, json!(3.0));
                turn("5 and 3", vec![])
            }
            _ => panic!("unexpected model request"),
        },
        AgentConfig {
            max_rounds: 3,
            max_tool_calls: 3,
        },
    );
    let events = Events::default();
    let result = runtime
        .run(request(), CancellationToken::new(), &events)
        .await
        .unwrap();
    assert_eq!(result.answer, "5 and 3");
    assert_eq!((result.rounds, result.tool_calls), (3, 3));
    let events = events.finished();
    assert!(
        matches!(events.last(), Some(AgentEvent::RunCompleted { run_id, .. }) if *run_id == result.run_id)
    );
    let calls: Vec<_> = events
        .iter()
        .filter_map(|e| match e {
            AgentEvent::ToolCallStarted { call_id, .. } => Some((call_id.as_str(), None)),
            AgentEvent::ToolCallFinished {
                call_id, success, ..
            } => Some((call_id.as_str(), Some(*success))),
            _ => None,
        })
        .collect();
    assert_eq!(
        calls,
        [
            ("a", None),
            ("a", Some(true)),
            ("b", None),
            ("b", Some(false)),
            ("c", None),
            ("c", Some(true))
        ]
    );
}

#[tokio::test]
async fn invalid_or_precancelled_tasks_never_start_a_round() {
    let runtime = runtime(
        |_, _| panic!("unexpected model request"),
        AgentConfig::default(),
    );
    let token = CancellationToken::new();
    token.cancel();
    let events = Events::default();
    assert_eq!(
        runtime.run(request(), token, &events).await.unwrap_err(),
        AgentError::Cancelled
    );
    assert!(matches!(
        events.finished().as_slice(),
        [_, AgentEvent::RunCancelled { .. }]
    ));

    let events = Events::default();
    let blank = AgentRequest {
        message: "  ".into(),
        ..request()
    };
    assert_eq!(
        runtime
            .run(blank, CancellationToken::new(), &events)
            .await
            .unwrap_err(),
        AgentError::InvalidRequest
    );
    assert!(matches!(
        events.finished().as_slice(),
        [_, AgentEvent::RunFailed { .. }]
    ));
}

#[tokio::test]
async fn rejects_invalid_batches_before_any_tool_runs() {
    for (script, rounds, calls, expected) in [
        (
            (|_, _| turn("", vec![calculate("a", "add", 1, 1)])) as Script,
            1,
            1,
            AgentError::MaxRoundsExceeded,
        ),
        (
            |_, _| {
                turn(
                    "",
                    vec![calculate("a", "add", 1, 1), calculate("b", "add", 1, 1)],
                )
            },
            2,
            1,
            AgentError::MaxToolCallsExceeded,
        ),
        (
            |_, _| {
                turn(
                    "",
                    vec![calculate("a", "add", 1, 1), calculate("a", "add", 1, 1)],
                )
            },
            2,
            2,
            AgentError::Protocol,
        ),
        (|_, _| turn(" ", vec![]), 1, 1, AgentError::EmptyAnswer),
    ] {
        let events = Events::default();
        let runtime = runtime(
            script,
            AgentConfig {
                max_rounds: rounds,
                max_tool_calls: calls,
            },
        );
        assert_eq!(
            runtime
                .run(request(), CancellationToken::new(), &events)
                .await
                .unwrap_err(),
            expected
        );
        let events = events.finished();
        assert!(
            !events
                .iter()
                .any(|e| matches!(e, AgentEvent::ToolCallStarted { .. }))
        );
        assert!(
            matches!(events.last(), Some(AgentEvent::RunFailed { error, .. }) if *error == expected)
        );
    }
}

struct WaitingTool;

impl ResponsesTool for WaitingTool {}

#[async_trait::async_trait]
impl Tool for WaitingTool {
    fn definition(&self) -> ToolDefinition {
        ToolDefinition {
            name: "wait".into(),
            description: String::new(),
            parameters: json!({}),
        }
    }
    async fn execute(&self, _: Value) -> Result<ToolResult, ToolError> {
        tokio::time::sleep(Duration::from_secs(600)).await;
        Ok(ToolResult::success(json!("done")))
    }
}

#[tokio::test(start_paused = true)]
async fn cancellation_interrupts_model_or_tool_and_skips_remaining_calls() {
    for (script, expected_calls) in [
        ((|_, _| None) as Script, 0),
        (
            |_, _| {
                turn(
                    "",
                    vec![
                        ToolCall {
                            call_id: "a".into(),
                            name: "wait".into(),
                            arguments: "{}".into(),
                        },
                        calculate("b", "add", 1, 2),
                    ],
                )
            },
            1,
        ),
    ] {
        let runtime = runtime(script, AgentConfig::default());
        let token = CancellationToken::new();
        let events = Events::default();
        // Poll run to its first suspension before cancelling.
        let (result, ()) = tokio::join!(biased;
            runtime.run(request(), token.clone(), &events),
            async { token.cancel() }
        );
        assert_eq!(result.unwrap_err(), AgentError::Cancelled);
        let events = events.finished();
        assert_eq!(
            events
                .iter()
                .filter(|e| matches!(e, AgentEvent::RoundStarted { .. }))
                .count(),
            1
        );
        assert_eq!(
            events
                .iter()
                .filter(|e| matches!(e, AgentEvent::ToolCallStarted { .. }))
                .count(),
            expected_calls
        );
        assert!(matches!(
            events.last(),
            Some(AgentEvent::RunCancelled { .. })
        ));
    }
}

#[tokio::test(start_paused = true)]
async fn long_running_tool_and_task_can_finish_without_a_deadline() {
    let runtime = runtime(
        |round, outputs| match round {
            1 => turn(
                "",
                vec![ToolCall {
                    call_id: "slow".into(),
                    name: "wait".into(),
                    arguments: "{}".into(),
                }],
            ),
            2 => {
                assert!(outputs[0].result.success);
                turn("done", vec![])
            }
            _ => panic!("unexpected round"),
        },
        AgentConfig::default(),
    );
    let events = Events::default();
    let result = runtime
        .run(request(), CancellationToken::new(), &events)
        .await
        .unwrap();
    assert!(result.elapsed >= Duration::from_secs(600));
    assert!(matches!(
        events.finished().last(),
        Some(AgentEvent::RunCompleted { .. })
    ));
}
