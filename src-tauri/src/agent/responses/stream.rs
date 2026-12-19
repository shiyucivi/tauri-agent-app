use crate::{
    agent::{AgentError, ModelEvent, ModelEventSink},
    llm::{deserialize, ensure_completed},
    tools::ToolCall,
};
use async_openai::{
    Client,
    config::OpenAIConfig,
    error::OpenAIError,
    types::responses::{
        CreateResponse, FunctionToolCall, OutputItem, OutputStatus, Response, ResponseStreamEvent,
    },
};
use futures::StreamExt;
use serde_json::Value;
use std::collections::{HashMap, HashSet};

/// Argument events identify an output item, while the UI tracks the tool's call_id.
/// These previews are local to one round and never populate ModelTurn.
#[derive(Default)]
struct ToolPreviews {
    calls: HashMap<u32, FunctionToolCall>,
    ready: HashSet<String>,
}

impl ToolPreviews {
    fn start(&mut self, index: u32, call: FunctionToolCall, events: &dyn ModelEventSink) {
        if call.call_id.is_empty()
            || self.ready.contains(&call.call_id)
            || self.calls.contains_key(&index)
        {
            return;
        }
        events.emit(ModelEvent::ToolCallStarted {
            call_id: call.call_id.clone(),
            name: call.name.clone(),
        });
        self.calls.insert(index, call);
    }

    fn pending(&self, index: u32, item_id: &str) -> Option<&FunctionToolCall> {
        self.calls.get(&index).filter(|call| {
            call.id.as_deref().is_none_or(|id| id == item_id) && !self.ready.contains(&call.call_id)
        })
    }

    fn finish(&mut self, call: FunctionToolCall, events: &dyn ModelEventSink) {
        // Providers may send both arguments.done and output_item.done, or only the latter.
        if !call.call_id.is_empty() && self.ready.insert(call.call_id.clone()) {
            events.emit(ModelEvent::ToolCallReady {
                call: ToolCall {
                    call_id: call.call_id,
                    name: call.name,
                    arguments: call.arguments,
                },
            });
        }
    }
}

/// The runtime cancels by dropping this future, including the upstream stream.
pub(super) async fn receive(
    client: &Client<OpenAIConfig>,
    request: CreateResponse,
    events: &dyn ModelEventSink,
) -> Result<(Response, String), AgentError> {
    let mut stream = client
        .responses()
        .create_stream_byot::<_, Value>(request)
        .await
        .map_err(|_| AgentError::ModelRequest)?;
    let mut text = String::new();
    let mut previews = ToolPreviews::default();
    while let Some(item) = stream.next().await {
        let event =
            item.and_then(deserialize::<ResponseStreamEvent>)
                .map_err(|error| match error {
                    OpenAIError::JSONDeserialize(..) => AgentError::Protocol,
                    OpenAIError::StreamError(_) | OpenAIError::Reqwest(_) => {
                        AgentError::StreamInterrupted
                    }
                    _ => AgentError::ModelRequest,
                })?;
        match event {
            ResponseStreamEvent::ResponseOutputTextDelta(delta) => {
                text.push_str(&delta.delta);
                events.emit(ModelEvent::TextDelta {
                    content: delta.delta,
                });
            }
            ResponseStreamEvent::ResponseOutputItemAdded(added) => {
                if let OutputItem::FunctionCall(call) = added.item {
                    previews.start(added.output_index, call, events);
                }
            }
            ResponseStreamEvent::ResponseFunctionCallArgumentsDelta(delta) => {
                if let Some(call) = previews.pending(delta.output_index, &delta.item_id) {
                    events.emit(ModelEvent::ToolCallArgumentsDelta {
                        call_id: call.call_id.clone(),
                        delta: delta.delta,
                    });
                }
            }
            ResponseStreamEvent::ResponseFunctionCallArgumentsDone(done) => {
                if let Some(mut call) = previews.pending(done.output_index, &done.item_id).cloned()
                {
                    call.arguments = done.arguments;
                    previews.finish(call, events);
                }
            }
            ResponseStreamEvent::ResponseOutputItemDone(done) => {
                if let OutputItem::FunctionCall(call) = done.item {
                    if !matches!(call.status, Some(OutputStatus::Incomplete)) {
                        previews.finish(call, events);
                    }
                }
            }
            ResponseStreamEvent::ResponseCompleted(done) => {
                ensure_completed(&done.response).map_err(|_| AgentError::Incomplete)?;
                return Ok((done.response, text));
            }
            ResponseStreamEvent::ResponseFailed(_) | ResponseStreamEvent::ResponseError(_) => {
                return Err(AgentError::ModelRequest);
            }
            ResponseStreamEvent::ResponseIncomplete(_) => return Err(AgentError::Incomplete),
            ResponseStreamEvent::ResponseRefusalDelta(_)
            | ResponseStreamEvent::ResponseRefusalDone(_) => {
                return Err(AgentError::Refused);
            }
            // Only the completed response supplies executable calls and history.
            _ => {}
        }
    }
    Err(AgentError::StreamInterrupted)
}
