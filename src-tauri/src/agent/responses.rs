mod stream;

use super::{
    AgentError, AgentModel, AgentRequest, ModelEvent, ModelEventSink, ModelRun, ModelTurn,
};
use crate::{
    api_config::ApiConfig,
    context::{Compressor, ContextConfig, ContextWindow, SummaryCache, estimate_tokens, usage},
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
    context: ContextConfig,
    cache: Option<SummaryCache>,
}

impl ResponsesAdapter {
    pub fn new(client: Client<OpenAIConfig>, config: ApiConfig) -> Self {
        Self {
            client,
            config,
            context: ContextConfig::default(),
            cache: None,
        }
    }

    pub fn with_context(mut self, context: ContextConfig) -> Self {
        self.context = context;
        self
    }

    pub(crate) fn with_session_cache(mut self, cache: SummaryCache) -> Self {
        self.cache = Some(cache);
        self
    }
}

fn protocol_tokens(value: &(impl serde::Serialize + ?Sized)) -> Result<usize, AgentError> {
    let json = serde_json::to_string(value).map_err(|_| AgentError::RequestBuild)?;
    Ok(estimate_tokens(&json))
}

struct ResponsesRun<'a> {
    adapter: ResponsesAdapter,
    model: String,
    tools: Vec<Tool>,
    history: Vec<InputItem>,
    window: ContextWindow<'a>,
    compressor: Compressor,
    // Items from the latest completed response are counted with their tool results.
    counted_items: usize,
}

impl AgentModel for ResponsesAdapter {
    fn start<'a>(
        &self,
        request: &AgentRequest,
        tools: &ToolRegistry,
        exchanges: &'a [Exchange],
    ) -> Result<Box<dyn ModelRun + 'a>, AgentError> {
        let tools = tools.responses_tools();
        let mut required = 12
            + estimate_tokens(request.message.trim())
            + estimate_tokens(self.config.system_prompt.trim());
        if !tools.is_empty() {
            required += protocol_tokens(&tools)?;
        }
        let window = ContextWindow::new(self.context, exchanges, required)
            .ok_or(AgentError::ContextExceeded)?;
        let exchanges = &exchanges[window.stats.omitted_exchanges..];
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
            tools,
            window,
            compressor: Compressor::new(self.cache.clone().unwrap_or_default()),
            counted_items: history.len(),
            history,
        }))
    }
}

#[async_trait::async_trait]
impl ModelRun for ResponsesRun<'_> {
    async fn next(
        &mut self,
        outputs: Vec<ToolOutput>,
        events: &dyn ModelEventSink,
    ) -> Result<ModelTurn, AgentError> {
        for output in outputs {
            self.history
                .push(tool_output_item(output).map_err(|_| AgentError::Protocol)?);
        }
        let previous = self.window.stats.omitted_exchanges;
        self.window.stats.summary_usage = Default::default();
        if self.counted_items < self.history.len() {
            let extra = protocol_tokens(&self.history[self.counted_items..])?;
            self.window
                .extend(extra)
                .ok_or(AgentError::ContextExceeded)?;
        }
        if let Some((covered, budget)) = self.window.summary_plan() {
            let summary = self
                .compressor
                .compress(
                    &self.adapter.client,
                    self.model.trim(),
                    &self.window.history[..covered],
                    self.window.stats.input_budget,
                    budget,
                    &mut self.window.stats.summary_usage,
                )
                .await;
            if let Some(text) = summary {
                self.window.install_summary(covered, text);
            }
        }
        let removed = self.window.stats.omitted_exchanges - previous;
        self.history.drain(..2 * removed);
        self.counted_items = self.history.len();
        // Keep the summary outside the replay log so it cannot shift pair
        // boundaries or be counted again as a model/tool result.
        let mut input = Vec::with_capacity(self.history.len() + 1);
        if !self.window.summary.is_empty() {
            input.push(
                EasyInputMessage {
                    role: Role::Assistant,
                    content: self.window.summary.as_str().into(),
                    ..Default::default()
                }
                .into(),
            );
        }
        input.extend(self.history.iter().cloned());
        let mut request = self
            .adapter
            .config
            .response_request(&self.model, input)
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
        let usage = usage(&response);
        self.history
            .extend(response.output.into_iter().map(InputItem::from));
        Ok(ModelTurn {
            text,
            tool_calls,
            usage,
            context: Some(self.window.stats),
        })
    }
}
