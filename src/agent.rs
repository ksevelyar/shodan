use std::{error::Error, fmt, time::Duration};

use tokio::{sync::mpsc, time::Instant};

use crate::{
    providers,
    sessions::{AbortOutcome, PartialResponse, ResponseStatistics, Session, SessionRecord},
    tools::{ToolCall, ToolOutput},
};

pub enum Command {
    Submit(Vec<Message>),
    AbortResponse,
    Shutdown,
    StartSession { prompt: Prompt },
    ReconnectMcp,
    SelectModel { provider: String, model: String },
}

#[derive(Clone)]
pub enum McpStatus {
    Ready,
    Connecting(Instant),
    Failed(ApplicationError),
}

pub struct DisplayStatus {
    pub prompt_name: String,
    pub session_start: String,
    pub tool_count: usize,
    pub model: String,
    pub statistics: Statistics,
    pub context_budget: Option<u64>,
    pub turn_started: Option<Instant>,
    pub mcp: McpStatus,
}

pub struct Display {
    pub messages: Vec<Message>,
    pub status: DisplayStatus,
}

pub enum Update {
    Started(Display),
    Status(DisplayStatus),
    Fatal(ApplicationError),
    CommandRejected(ApplicationError),
    MessageAdded(Message),
    ResponseDelta(ResponseDelta),
    ResponseFinished(ResponseOutcome),
    SessionStarted {
        messages: Vec<Message>,
        prefill: Option<String>,
    },
    SessionRequestFinished,
    TurnFinished(TurnOutcome),
}

pub enum ResponseDelta {
    Text(String),
    Thinking(String),
}

pub enum ResponseOutcome {
    Completed { calls: Vec<ToolCall> },
    Interrupted { error: Option<String> },
}

pub enum TurnOutcome {
    Completed {
        response: String,
        statistics: Statistics,
    },
    Failed {
        error: ApplicationError,
        statistics: Statistics,
    },
    Aborted,
}

#[derive(Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Message {
    System(String),
    Text(String),
    Image(#[serde(with = "image_data")] Vec<u8>),
    ModelResponse {
        content: String,
        thinking: String,
        tool_calls: Vec<ToolCall>,
    },
    InterruptedModelResponse {
        content: String,
        thinking: String,
    },
    ToolResult {
        call_id: String,
        result: ToolOutput,
    },
    FailedResponse(String),
    ApplicationError(String),
}

mod image_data {
    use base64::Engine;
    use serde::{Deserialize, Deserializer, Serializer, de::Error};

    pub(super) fn serialize<S: Serializer>(bytes: &[u8], serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&base64::engine::general_purpose::STANDARD.encode(bytes))
    }

    pub(super) fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<Vec<u8>, D::Error> {
        let encoded = String::deserialize(deserializer)?;
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(encoded)
            .map_err(D::Error::custom)?;
        crate::images::get_media_type(&bytes).map_err(D::Error::custom)?;
        Ok(bytes)
    }
}

pub(crate) fn build_display_messages(history: &[SessionRecord]) -> Vec<Message> {
    let mut messages = Vec::with_capacity(history.len());
    for record in history {
        match record {
            SessionRecord::SystemMessage { content, .. } => {
                messages.push(Message::System(content.clone()));
            }
            SessionRecord::UserMessage { content, .. } => {
                messages.extend(content.iter().cloned());
            }
            SessionRecord::Response {
                content,
                thinking,
                tool_calls,
                ..
            } => {
                messages.push(Message::ModelResponse {
                    content: content.clone(),
                    thinking: thinking.clone(),
                    tool_calls: tool_calls.clone(),
                });
            }
            SessionRecord::Retry {
                partial_response,
                error,
                ..
            } => {
                if let Some(partial) = partial_response.as_ref().and_then(display_partial) {
                    messages.push(partial);
                }
                messages.push(Message::ApplicationError(error.clone()));
            }
            SessionRecord::Failure {
                partial_response,
                error,
                ..
            } => {
                if let Some(partial) = partial_response.as_ref().and_then(display_partial) {
                    messages.push(partial);
                }
                if let Some(error) = error {
                    messages.push(Message::ApplicationError(error.clone()));
                }
            }
            SessionRecord::Abort {
                outcome: AbortOutcome::Response { partial_response },
                ..
            } => {
                if let Some(partial) = display_partial(partial_response) {
                    messages.push(partial);
                }
                messages.push(Message::ApplicationError("Request was aborted".to_owned()));
            }
            SessionRecord::ToolResult {
                call_id, result, ..
            } => {
                messages.push(Message::ToolResult {
                    call_id: call_id.clone(),
                    result: result.clone(),
                });
            }
            SessionRecord::ApplicationError { message, .. } => {
                messages.push(Message::ApplicationError(message.clone()));
            }
        }
    }
    messages
}

fn display_partial(partial: &PartialResponse) -> Option<Message> {
    if partial.content.is_empty() && partial.thinking.is_empty() {
        return None;
    }
    Some(Message::InterruptedModelResponse {
        content: partial.content.clone(),
        thinking: partial.thinking.clone(),
    })
}

pub use crate::providers::{Model, ProviderSelection, ThinkingLevel};
pub use crate::sessions::Statistics;

#[derive(Clone)]
pub struct Prompt {
    pub name: String,
    pub instructions: Option<String>,
    pub tools: Vec<String>,
    pub mcp_servers: Vec<String>,
}

impl Default for Prompt {
    fn default() -> Self {
        Self {
            name: "blank".to_owned(),
            instructions: None,
            tools: Vec::new(),
            mcp_servers: Vec::new(),
        }
    }
}

pub struct AgentBuilder {
    pub(crate) state_directory: Option<std::path::PathBuf>,
    pub(crate) working_directory: Option<std::path::PathBuf>,
    pub(crate) provider: providers::ProviderSettings,
    pub(crate) other_providers: Vec<providers::ProviderSettings>,
    pub(crate) initial_model: providers::Model,
    pub(crate) record: bool,
    pub(crate) selected_session: Option<crate::sessions::SelectedSession>,
    pub(crate) prompt: Prompt,
    pub(crate) mcp_servers: std::collections::BTreeMap<String, crate::tools::McpServer>,
    pub(crate) webpage_proxy: Option<reqwest::Url>,
}

impl AgentBuilder {
    pub fn new(provider: ProviderSelection, model: Model) -> Self {
        let provider = providers::ProviderSettings {
            state_directory: None,
            selection: provider,
            models: vec![model.clone()],
            proxy: None,
        };
        Self {
            state_directory: None,
            working_directory: None,
            provider,
            other_providers: Vec::new(),
            initial_model: model,
            record: false,
            selected_session: None,
            prompt: Prompt::default(),
            mcp_servers: std::collections::BTreeMap::new(),
            webpage_proxy: None,
        }
    }

    pub fn with_working_directory(mut self, directory: impl Into<std::path::PathBuf>) -> Self {
        self.working_directory = Some(directory.into());
        self
    }

    pub fn with_persistent_sessions(mut self, directory: impl Into<std::path::PathBuf>) -> Self {
        self.state_directory = Some(directory.into());
        self
    }

    pub fn with_prompt(mut self, prompt: Prompt) -> Self {
        self.prompt = prompt;
        self
    }

    #[doc = "# Errors\nReturns an error if the agent cannot be initialized."]
    pub async fn build(
        self,
    ) -> Result<(Agent, AgentInput, mpsc::UnboundedReceiver<Update>), ApplicationError> {
        let (event_sender, events) = mpsc::unbounded_channel();
        let state = build_agent(self, event_sender.clone()).await?;
        let (updates, receiver) = mpsc::unbounded_channel();
        Ok((
            Agent {
                state,
                events,
                updates,
            },
            AgentInput {
                events: event_sender,
            },
            receiver,
        ))
    }
}

#[derive(Clone)]
pub struct AgentInput {
    events: ApplicationEventSender,
}

impl AgentInput {
    #[doc = "# Errors\nReturns an error if the agent has stopped."]
    pub fn send(&self, command: Command) -> Result<(), ApplicationError> {
        self.events
            .send(ApplicationEvent::Command(command))
            .map_err(|_| {
                ApplicationError::Output("Agent stopped before receiving the command".to_owned())
            })
    }
}

pub struct Agent {
    state: AgentState,
    events: ApplicationEvents,
    updates: mpsc::UnboundedSender<Update>,
}

impl Agent {
    #[doc = "# Errors\nReturns an error if the agent cannot run."]
    pub async fn run(mut self) -> Result<(), ApplicationError> {
        let display = Display {
            messages: build_display_messages(&self.state.session.history),
            status: self.state.get_display_status(),
        };
        if self.updates.send(Update::Started(display)).is_err() {
            return Ok(());
        }
        run_events(&mut self.state, &mut self.events, self.updates).await
    }
}

pub(crate) enum ApplicationEvent {
    Command(Command),
    Provider(ProviderEvent),
    Tool(ToolEvent),
}

pub(crate) enum ProviderEvent {
    ContextResolved {
        provider: String,
        model: String,
        budget: u64,
    },
    TextDelta {
        id: u64,
        content: String,
    },
    ThinkingDelta {
        id: u64,
        content: String,
    },
    ResponseCompleted {
        id: u64,
        calls: Vec<ToolCall>,
        provider_output: Vec<serde_json::Value>,
        input_tokens: u64,
        output_tokens: u64,
        cached_tokens: u64,
        usage_available: bool,
        cost: Option<f64>,
    },
    RequestFailed {
        id: u64,
        error: crate::providers::ProviderError,
    },
    RetryScheduled {
        id: u64,
        explanation: String,
        delay: Duration,
        retry_number: usize,
        retry_limit: usize,
        cost: Option<f64>,
    },
    RetriesExhausted {
        id: u64,
        explanation: String,
        retries: usize,
        cost: Option<f64>,
    },
}

pub(crate) enum ToolEvent {
    McpConnected {
        session_id: String,
        tools: Result<Vec<serde_json::Value>, ApplicationError>,
    },
    Failed(ApplicationError),
    ToolResult {
        id: u64,
        call_id: String,
        result: ToolOutput,
    },
    BatchCompleted {
        id: u64,
    },
}

impl ProviderEvent {
    fn get_id(&self) -> Option<u64> {
        match self {
            Self::TextDelta { id, .. }
            | Self::ThinkingDelta { id, .. }
            | Self::ResponseCompleted { id, .. }
            | Self::RequestFailed { id, .. }
            | Self::RetryScheduled { id, .. }
            | Self::RetriesExhausted { id, .. } => Some(*id),
            Self::ContextResolved { .. } => None,
        }
    }
}

type ApplicationEvents = mpsc::UnboundedReceiver<ApplicationEvent>;
pub(crate) type ApplicationEventSender = mpsc::UnboundedSender<ApplicationEvent>;

#[derive(Clone, Debug)]
pub enum ApplicationError {
    Arguments(String),
    Input(String),
    Configuration(String),
    Provider(String),
    Recording(String),
    Terminal(String),
    Output(String),
    Tool(String),
}

impl fmt::Display for ApplicationError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (category, message) = match self {
            Self::Arguments(message) => ("arguments", message),
            Self::Input(message) => ("input", message),
            Self::Configuration(message) => ("configuration", message),
            Self::Provider(message) => return formatter.write_str(message),
            Self::Recording(message) => ("recording", message),
            Self::Terminal(message) => ("terminal", message),
            Self::Output(message) => ("output", message),
            Self::Tool(message) => ("tool", message),
        };
        write!(formatter, "{category}: {message}")
    }
}

impl Error for ApplicationError {}

struct ActiveTurn {
    id: u64,
    provider: String,
    model: providers::Model,
    aborted: bool,
}

struct AgentState {
    session: Session,
    next_turn_id: u64,
    models: Vec<(String, providers::Model)>,
    active_turn: Option<ActiveTurn>,
    provider_worker: providers::ProviderWorker,
    updates: Vec<Update>,
    tools: crate::tools::ToolsWorker,
    mcp_status: McpStatus,
    mcp_tools: Vec<serde_json::Value>,
}

impl AgentState {
    fn get_display_status(&self) -> DisplayStatus {
        let thinking = self
            .session
            .model
            .thinking_level
            .map_or_else(String::new, |level| {
                format!(" {}", level.as_provider_value())
            });
        DisplayStatus {
            prompt_name: self.session.get_prompt().name.clone(),
            session_start: self.session.get_start(),
            tool_count: self.session.get_prompt().tools.len() + self.mcp_tools.len(),
            model: format!(
                "{} {}{thinking}",
                self.session.provider, self.session.model.name
            ),
            statistics: self.session.statistics.clone(),
            context_budget: self.session.get_context_budget(),
            turn_started: self.session.get_turn_started(),
            mcp: self.mcp_status.clone(),
        }
    }
}

fn validate_tools(prompt: &Prompt) -> Result<(), ApplicationError> {
    let mut selected = std::collections::BTreeSet::new();
    for name in &prompt.tools {
        if !crate::tools::is_builtin(name) {
            return Err(ApplicationError::Configuration(format!(
                "Unknown built-in tool: {name}"
            )));
        }
        if !selected.insert(name) {
            return Err(ApplicationError::Configuration(format!(
                "Duplicate built-in tool: {name}"
            )));
        }
    }
    Ok(())
}

async fn build_agent(
    settings: AgentBuilder,
    event_sender: ApplicationEventSender,
) -> Result<AgentState, ApplicationError> {
    validate_tools(&settings.prompt)?;
    let record = settings.record;
    let models = std::iter::once(&settings.provider)
        .chain(&settings.other_providers)
        .flat_map(|provider| {
            provider
                .models
                .iter()
                .cloned()
                .map(|model| (provider.selection.get_name().to_owned(), model))
        })
        .collect();
    let initial_provider = settings.provider.selection.get_name().to_owned();
    let providers = providers::Providers::build(settings.provider, settings.other_providers)?;
    let working_directory = settings
        .working_directory
        .as_deref()
        .map(std::fs::canonicalize)
        .transpose()
        .map_err(|error| {
            ApplicationError::Configuration(format!("Failed to resolve working directory: {error}"))
        })?;
    let session_directory = settings
        .state_directory
        .as_deref()
        .map(|directory| {
            working_directory
                .as_deref()
                .map(|working_directory| {
                    crate::sessions::get_storage_directory(directory, working_directory)
                })
                .ok_or_else(|| {
                    ApplicationError::Configuration(
                        "Persistent sessions require a working directory".to_owned(),
                    )
                })
        })
        .transpose()?;
    let session = Session::build(
        session_directory.as_deref(),
        settings.selected_session,
        initial_provider,
        settings.initial_model,
        settings.prompt,
    )
    .await?;
    let recordings = if record {
        Some(
            settings
                .state_directory
                .as_ref()
                .ok_or_else(|| {
                    ApplicationError::Configuration(
                        "Recording requires a state directory".to_owned(),
                    )
                })?
                .join("recordings"),
        )
    } else {
        None
    };
    let provider_worker =
        providers::ProviderWorker::start(providers, recordings.clone(), event_sender.clone());
    let tools = crate::tools::ToolsWorker::start(
        settings.webpage_proxy,
        working_directory,
        settings.mcp_servers,
        recordings,
        event_sender.clone(),
    );
    let mut agent = AgentState {
        session,
        next_turn_id: 0,
        models,
        active_turn: None,
        provider_worker,
        tools,
        mcp_status: McpStatus::Ready,
        mcp_tools: Vec::new(),
        updates: Vec::new(),
    };
    refresh_context_budget(&mut agent)?;
    configure_tools(&mut agent)?;
    Ok(agent)
}

fn configure_tools(agent: &mut AgentState) -> Result<(), ApplicationError> {
    let prompt = agent.session.get_prompt();
    agent.tools.send(crate::tools::Command::Configure {
        session_id: agent.session.get_identifier().to_owned(),
        builtin_tools: prompt.tools.clone(),
        mcp_servers: prompt.mcp_servers.clone(),
    })?;
    agent.mcp_tools.clear();
    agent.mcp_status = if prompt.mcp_servers.is_empty() {
        McpStatus::Ready
    } else {
        McpStatus::Connecting(Instant::now())
    };
    Ok(())
}

async fn run_events(
    agent: &mut AgentState,
    events: &mut ApplicationEvents,
    updates: mpsc::UnboundedSender<Update>,
) -> Result<(), ApplicationError> {
    loop {
        let Some(event) = events.recv().await else {
            return Ok(());
        };
        let is_delta = matches!(
            &event,
            ApplicationEvent::Provider(
                ProviderEvent::TextDelta { .. } | ProviderEvent::ThinkingDelta { .. }
            )
        );
        let result = match event {
            ApplicationEvent::Command(command) => apply_command(agent, command).await,
            ApplicationEvent::Provider(event) => apply_provider_event(agent, event).map(|()| false),
            ApplicationEvent::Tool(event) => apply_tool_event(agent, event).map(|()| false),
        };
        if let Err(error) = &result {
            if agent.active_turn.is_some() {
                fail_active_turn(agent, error.clone());
            }
            agent.updates.push(Update::Fatal(error.clone()));
        }
        if !is_delta
            && updates
                .send(Update::Status(agent.get_display_status()))
                .is_err()
        {
            return Ok(());
        }
        for update in agent.updates.drain(..) {
            if updates.send(update).is_err() {
                return Ok(());
            }
        }
        if result? {
            return Ok(());
        }
    }
}

async fn start_session(agent: &mut AgentState, prompt: Prompt) -> Result<(), ApplicationError> {
    let prefill = agent.session.start_session(prompt).await?;
    refresh_context_budget(agent)?;
    configure_tools(agent)?;
    let messages = build_display_messages(&agent.session.history);
    agent
        .updates
        .push(Update::SessionStarted { messages, prefill });
    Ok(())
}

fn queue_response_start(agent: &mut AgentState) {
    agent
        .updates
        .push(Update::MessageAdded(Message::ModelResponse {
            content: String::new(),
            thinking: String::new(),
            tool_calls: Vec::new(),
        }));
}

fn queue_interrupted_response(agent: &mut AgentState, error: Option<String>) {
    agent
        .updates
        .push(Update::ResponseFinished(ResponseOutcome::Interrupted {
            error,
        }));
}

fn record_tool_result(
    agent: &mut AgentState,
    call_id: String,
    result: ToolOutput,
) -> Result<(), ApplicationError> {
    agent
        .session
        .record_tool_result(call_id.clone(), result.clone())?;
    agent
        .updates
        .push(Update::MessageAdded(Message::ToolResult {
            call_id,
            result,
        }));
    Ok(())
}

fn complete_turn(agent: &mut AgentState) {
    agent.active_turn = None;
    agent.session.finish_turn_measurement();
    let response = agent
        .session
        .get_final_response()
        .expect("a completed turn has a final response")
        .to_owned();
    agent
        .updates
        .push(Update::TurnFinished(TurnOutcome::Completed {
            response,
            statistics: agent.session.statistics.clone(),
        }));
}

fn fail_active_turn(agent: &mut AgentState, error: ApplicationError) {
    agent.active_turn = None;
    agent.session.finish_turn_measurement();
    agent
        .updates
        .push(Update::TurnFinished(TurnOutcome::Failed {
            error,
            statistics: agent.session.statistics.clone(),
        }));
}

fn abort_turn(agent: &mut AgentState) {
    agent.active_turn = None;
    agent.session.finish_turn_measurement();
    agent
        .updates
        .push(Update::TurnFinished(TurnOutcome::Aborted));
}

fn is_active_turn(agent: &AgentState, id: u64) -> bool {
    agent.active_turn.as_ref().is_some_and(|turn| turn.id == id)
}

fn validate_submission(agent: &AgentState, messages: &[Message]) -> Result<(), ApplicationError> {
    if agent.active_turn.is_some() {
        return Err(ApplicationError::Input(
            "A turn is already in progress".to_owned(),
        ));
    }
    if messages.is_empty() {
        return Err(ApplicationError::Input(
            "A submission must contain a message".to_owned(),
        ));
    }
    for message in messages {
        match message {
            Message::Text(_) => {}
            Message::Image(bytes) => {
                if !agent.session.model.image {
                    return Err(ApplicationError::Input(
                        "The selected model does not support images".to_owned(),
                    ));
                }
                crate::images::get_media_type(bytes).map_err(ApplicationError::Input)?;
            }
            _ => {
                return Err(ApplicationError::Input(
                    "Only text and image messages can be submitted".to_owned(),
                ));
            }
        }
    }
    Ok(())
}

fn submit_messages(agent: &mut AgentState, messages: Vec<Message>) -> Result<(), ApplicationError> {
    agent.session.start_turn_measurement();
    let id = agent.next_turn_id;
    agent.next_turn_id = agent.next_turn_id.wrapping_add(1);
    agent.active_turn = Some(ActiveTurn {
        id,
        provider: agent.session.provider.clone(),
        model: agent.session.model.clone(),
        aborted: false,
    });
    agent
        .session
        .record_user_message(messages, &agent.mcp_tools)?;
    queue_response_start(agent);
    start_response(agent)?;
    Ok(())
}

fn start_response(agent: &mut AgentState) -> Result<(), ApplicationError> {
    agent.session.start_model_response();
    agent.session.start_response_measurement();
    let turn = agent
        .active_turn
        .as_ref()
        .expect("a response has an active turn");
    let session_identifier = agent.session.get_identifier().to_owned();
    let request = providers::ModelRequest {
        provider: turn.provider.clone(),
        model: turn.model.clone(),
        history: agent.session.history.clone(),
        session_identifier,
        id: turn.id,
    };
    agent
        .provider_worker
        .send(providers::Command::Request(request))
}

fn abort_response(agent: &mut AgentState) -> Result<(), ApplicationError> {
    let Some(turn) = agent.active_turn.as_mut() else {
        return Ok(());
    };
    turn.aborted = true;
    let provider_cancel = agent.provider_worker.send(providers::Command::Cancel);
    let tools_cancel = agent.tools.send(crate::tools::Command::Cancel);
    provider_cancel?;
    tools_cancel?;
    if agent.session.has_active_response() {
        agent.session.mark_response_aborted()?;
        queue_interrupted_response(agent, Some("Request was aborted".to_owned()));
        abort_turn(agent);
    }
    Ok(())
}

fn fail_turn(
    agent: &mut AgentState,
    error: ApplicationError,
    cost: Option<f64>,
) -> Result<(), ApplicationError> {
    if matches!(error, ApplicationError::Recording(_)) {
        agent.session.fail_response(None, cost)?;
        queue_interrupted_response(agent, None);
        return Err(error);
    }
    let message = format!("Request failed: {error}");
    agent.session.fail_response(Some(message.clone()), cost)?;
    queue_interrupted_response(agent, Some(message));
    fail_active_turn(agent, error);
    Ok(())
}

fn fail_model_request(
    agent: &mut AgentState,
    error: providers::ProviderError,
) -> Result<(), ApplicationError> {
    let (error, cost) = match error {
        providers::ProviderError::RecoverableRequest { message, cost }
        | providers::ProviderError::NonRecoverableRequest { message, cost } => {
            (ApplicationError::Provider(message), cost)
        }
        providers::ProviderError::Recording(message) => {
            (ApplicationError::Recording(message), None)
        }
    };
    fail_turn(agent, error, cost)
}

fn finish_model_retries(
    agent: &mut AgentState,
    explanation: &str,
    retries: usize,
    cost: Option<f64>,
) -> Result<(), ApplicationError> {
    let message = agent
        .session
        .finish_exhausted_request(explanation, retries, cost)?;
    queue_interrupted_response(agent, Some(message.clone()));
    fail_active_turn(agent, ApplicationError::Provider(message));
    Ok(())
}

fn complete_model_response(
    agent: &mut AgentState,
    calls: Vec<ToolCall>,
    provider_output: Vec<serde_json::Value>,
    statistics: ResponseStatistics,
) -> Result<(), ApplicationError> {
    let Some(calls) = agent
        .session
        .complete_response(calls, provider_output, statistics)?
    else {
        return Ok(());
    };
    agent
        .updates
        .push(Update::ResponseFinished(ResponseOutcome::Completed {
            calls: calls.clone(),
        }));
    if agent.session.take_context_budget_retry() {
        agent
            .provider_worker
            .send(providers::Command::ContextBudget {
                provider: agent.session.provider.clone(),
                model: agent.session.model.name.clone(),
            })?;
    }
    if calls.is_empty() {
        complete_turn(agent);
        return Ok(());
    }
    let turn = agent
        .active_turn
        .as_ref()
        .expect("the response belongs to an active turn");
    agent.tools.send(crate::tools::Command::Execute {
        turn_id: turn.id,
        image: turn.model.image,
        calls,
    })
}

fn apply_mcp_configuration(
    agent: &mut AgentState,
    session_id: &str,
    tools: Result<Vec<serde_json::Value>, ApplicationError>,
) -> Result<(), ApplicationError> {
    if session_id != agent.session.get_identifier() {
        return Ok(());
    }
    match tools {
        Ok(tools) => {
            agent.mcp_tools = tools;
            agent.mcp_status = McpStatus::Ready;
        }
        Err(error) => {
            agent.mcp_status = McpStatus::Failed(error.clone());
            let message = error.to_string();
            agent.session.record_application_error(message.clone())?;
            agent
                .updates
                .push(Update::MessageAdded(Message::ApplicationError(message)));
        }
    }
    Ok(())
}

fn refresh_context_budget(agent: &mut AgentState) -> Result<(), ApplicationError> {
    agent.session.reset_context_budget();
    agent
        .provider_worker
        .send(providers::Command::ContextBudget {
            provider: agent.session.provider.clone(),
            model: agent.session.model.name.clone(),
        })
}

fn select_model(
    agent: &mut AgentState,
    provider: String,
    model: &str,
) -> Result<(), ApplicationError> {
    let selected = agent
        .models
        .iter()
        .find(|(name, configured)| name == &provider && configured.name == model)
        .ok_or_else(|| {
            ApplicationError::Configuration(format!("Model is not configured: {provider}/{model}"))
        })?
        .1
        .clone();
    agent.session.provider = provider;
    agent.session.model = selected;
    refresh_context_budget(agent)
}

async fn apply_command(agent: &mut AgentState, command: Command) -> Result<bool, ApplicationError> {
    match command {
        Command::Submit(messages) => match validate_submission(agent, &messages) {
            Ok(()) => submit_messages(agent, messages)?,
            Err(error) => agent.updates.push(Update::CommandRejected(error)),
        },
        Command::AbortResponse => abort_response(agent)?,
        Command::Shutdown => return Ok(true),
        Command::StartSession { prompt } => {
            if agent.active_turn.is_none() {
                match validate_tools(&prompt) {
                    Ok(()) => start_session(agent, prompt).await?,
                    Err(error) => agent.updates.push(Update::CommandRejected(error)),
                }
            }
            agent.updates.push(Update::SessionRequestFinished);
        }
        Command::ReconnectMcp => {
            if agent.active_turn.is_none() {
                configure_tools(agent)?;
            }
            agent.updates.push(Update::SessionRequestFinished);
        }
        Command::SelectModel { provider, model } => {
            select_model(agent, provider, &model)?;
        }
    }
    Ok(false)
}

fn apply_provider_event(
    agent: &mut AgentState,
    event: ProviderEvent,
) -> Result<(), ApplicationError> {
    if let ProviderEvent::RequestFailed {
        id,
        error: providers::ProviderError::Recording(message),
    } = &event
        && !is_active_turn(agent, *id)
    {
        return Err(ApplicationError::Recording(message.clone()));
    }
    if let Some(turn) = event.get_id()
        && !is_active_turn(agent, turn)
    {
        return Ok(());
    }
    match event {
        ProviderEvent::ContextResolved {
            provider,
            model,
            budget,
        } => {
            agent
                .session
                .resolve_context_budget(&provider, &model, budget);
        }
        ProviderEvent::TextDelta { content, .. } => {
            agent.session.append_response_text(&content);
            agent
                .updates
                .push(Update::ResponseDelta(ResponseDelta::Text(content)));
        }
        ProviderEvent::ThinkingDelta { content, .. } => {
            agent.session.append_response_thinking(&content);
            agent
                .updates
                .push(Update::ResponseDelta(ResponseDelta::Thinking(content)));
        }
        ProviderEvent::ResponseCompleted {
            calls,
            provider_output,
            input_tokens,
            output_tokens,
            cached_tokens,
            usage_available,
            cost,
            ..
        } => {
            complete_model_response(
                agent,
                calls,
                provider_output,
                ResponseStatistics {
                    input_tokens,
                    output_tokens,
                    cached_tokens,
                    usage_available,
                    response_duration: None,
                    cost: cost.filter(|value| value.is_finite() && *value >= 0.0),
                },
            )?;
        }
        ProviderEvent::RequestFailed { error, .. } => {
            fail_model_request(agent, error)?;
        }
        ProviderEvent::RetryScheduled {
            explanation,
            delay,
            retry_number,
            retry_limit,
            cost,
            ..
        } => {
            let message = format!(
                "Request failed: {explanation} Retrying in {} seconds (retry {retry_number} of {retry_limit}).",
                delay.as_secs()
            );
            agent.session.record_retry(message.clone(), cost)?;
            queue_interrupted_response(agent, Some(message));
            queue_response_start(agent);
        }
        ProviderEvent::RetriesExhausted {
            explanation,
            retries,
            cost,
            ..
        } => {
            finish_model_retries(agent, &explanation, retries, cost)?;
        }
    }
    Ok(())
}

fn apply_tool_event(agent: &mut AgentState, event: ToolEvent) -> Result<(), ApplicationError> {
    match event {
        ToolEvent::McpConnected { session_id, tools } => {
            apply_mcp_configuration(agent, &session_id, tools)?;
        }
        ToolEvent::Failed(error) => return Err(error),
        ToolEvent::ToolResult {
            id,
            call_id,
            result,
        } => {
            if is_active_turn(agent, id) {
                record_tool_result(agent, call_id, result)?;
            }
        }
        ToolEvent::BatchCompleted { id } => {
            if is_active_turn(agent, id) {
                if agent.active_turn.as_ref().is_some_and(|turn| turn.aborted) {
                    abort_turn(agent);
                } else {
                    queue_response_start(agent);
                    start_response(agent)?;
                }
            }
        }
    }
    Ok(())
}
