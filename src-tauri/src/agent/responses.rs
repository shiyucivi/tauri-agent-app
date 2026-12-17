use super::{AgentError, AgentModel, AgentRequest, ModelRun, ModelTurn};
use crate::{
    api_config::ApiConfig,
    llm::{create_response, ensure_completed, responses::tool_output_item},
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
    ) -> Result<Box<dyn ModelRun>, AgentError> {
        let user = EasyInputMessage {
            role: Role::User,
            content: request.message.trim().into(),
            ..Default::default()
        };
        Ok(Box::new(ResponsesRun {
            adapter: self.clone(),
            model: request.model.clone(),
            tools: tools.responses_tools(),
            history: vec![user.into()],
        }))
    }
}

#[async_trait::async_trait]
impl ModelRun for ResponsesRun {
    async fn next(&mut self, outputs: Vec<ToolOutput>) -> Result<ModelTurn, AgentError> {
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
            .stream(false)
            .build()
            .map_err(|_| AgentError::RequestBuild)?;
        let response = create_response(&self.adapter.client, request)
            .await
            .map_err(|_| AgentError::ModelRequest)?;
        ensure_completed(&response).map_err(|_| AgentError::Incomplete)?;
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
        let text = response.output_text();
        // store=false requires replaying every output item, including encrypted reasoning.
        self.history
            .extend(response.output.into_iter().map(InputItem::from));
        Ok(ModelTurn { text, tool_calls })
    }
}
