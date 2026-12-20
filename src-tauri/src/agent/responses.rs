mod stream;

use super::{
    AgentError, AgentModel, AgentRequest, ModelEvent, ModelEventSink, ModelRun, ModelTurn,
};
use crate::{
    api_config::ApiConfig,
    llm::responses::tool_output_item,
    session::Exchange,
    tools::{ToolOutput, ToolRegistry},
};
use async_openai::{
    Client,
    config::OpenAIConfig,
    types::responses::{
        EasyInputMessage, IncludeEnum, InputItem, OutputItem, OutputMessageContent, Role, Tool,
    },
};

#[derive(Clone)]
pub struct ResponsesAdapter {
    client: Client<OpenAIConfig>,
    config: ApiConfig,
}

impl ResponsesAdapter {
    pub fn new(client: Client<OpenAIConfig>, config: ApiConfig) -> Self {
        Self { client, config }
    }
}

struct ResponsesRun {
    adapter: ResponsesAdapter,
    model: String,
    tools: Vec<Tool>,
    history: Vec<InputItem>,
}

impl AgentModel for ResponsesAdapter {
    fn start(
        &self,
        request: &AgentRequest,
        tools: &ToolRegistry,
        exchanges: &[Exchange],
    ) -> Result<Box<dyn ModelRun>, AgentError> {
        let mut history = Vec::with_capacity(exchanges.len() * 2 + 1);
        let mut append = |role, text: &str| {
            history.push(
                EasyInputMessage {
                    role,
                    content: text.into(),
                    ..Default::default()
                }
                .into(),
            );
        };
        for exchange in exchanges {
            append(Role::User, &exchange.user);
            append(Role::Assistant, &exchange.assistant);
        }
        append(Role::User, request.message.trim());
        Ok(Box::new(ResponsesRun {
            adapter: self.clone(),
            model: request.model.clone(),
            tools: tools.responses_tools(),
            history,
        }))
    }
}

#[async_trait::async_trait]
impl ModelRun for ResponsesRun {
    async fn next(
        &mut self,
        outputs: Vec<ToolOutput>,
        events: &dyn ModelEventSink,
    ) -> Result<ModelTurn, AgentError> {
        for output in outputs {
            self.history
                .push(tool_output_item(output).map_err(|_| AgentError::Protocol)?);
        }
        let mut request = self
            .adapter
            .config
            .response_request(&self.model, self.history.clone())
            .map_err(|_| AgentError::RequestBuild)?;
        if !self.tools.is_empty() {
            request.tools(self.tools.clone());
        }
        let request = request
            .include(vec![IncludeEnum::ReasoningEncryptedContent])
            .stream(true)
            .build()
            .map_err(|_| AgentError::RequestBuild)?;
        let (response, streamed) = stream::receive(&self.adapter.client, request, events).await?;
        let mut tool_calls = Vec::new();
        for item in &response.output {
            match item {
                OutputItem::FunctionCall(call) => tool_calls.push(call.into()),
                OutputItem::Message(message)
                    if message
                        .content
                        .iter()
                        .any(|part| matches!(part, OutputMessageContent::Refusal(_))) =>
                {
                    return Err(AgentError::Refused);
                }
                _ => {}
            }
        }
        let mut text = response.output_text();
        // Some compatible providers send only the completed text or only deltas.
        // A completion is still mandatory, and already displayed text is never replayed.
        if let Some(full) = text.as_deref().filter(|s| !s.is_empty()) {
            if let Some(rest) = full.strip_prefix(&streamed).filter(|s| !s.is_empty()) {
                events.emit(ModelEvent::TextDelta {
                    content: rest.to_owned(),
                });
            }
        } else if !streamed.is_empty() {
            text = Some(streamed);
        }
        // store=false requires replaying every output item, including encrypted reasoning.
        self.history
            .extend(response.output.into_iter().map(InputItem::from));
        Ok(ModelTurn { text, tool_calls })
    }
}
