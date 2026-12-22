use std::{
    error::Error,
    fmt,
    io::{self, Write},
    time::Duration,
};

use futures_util::Stream;
use ratatui::backend::Backend;
use tokio::{sync::mpsc, time::Instant};

use crate::{
    cli::{self, CommandLine},
    providers,
    sessions::{Message, ResponseStatistics, Session, SessionRecord, SessionStart},
    settings::{self, ApplicationSettings, Mode},
    tools::{self, ToolCall, ToolOutput},
    tui::{self, TerminalMode},
};

#[doc = "# Errors\nReturns an error if the application cannot run."]
pub async fn run<BackendType, EventSource>(
    arguments: impl IntoIterator<Item = String>,
    create_terminal_resources: impl FnOnce() -> (BackendType, EventSource, TerminalMode),
    mut output: impl Write,
) -> Result<(), ApplicationError>
where
    BackendType: Backend + Send + 'static,
    BackendType::Error: Send + Sync + 'static,
    EventSource: Stream<Item = io::Result<crossterm::event::Event>> + Unpin + Send + 'static,
{
    let arguments = match cli::parse_command_line(arguments)? {
        CommandLine::Help => {
            writeln!(output, "{}", cli::format_help())
                .map_err(|error| ApplicationError::Output(error.to_string()))?;
            return Ok(());
        }
        CommandLine::Version => {
            writeln!(output, "shdn {}", env!("CARGO_PKG_VERSION"))
                .map_err(|error| ApplicationError::Output(error.to_string()))?;
            return Ok(());
        }
        CommandLine::Run(arguments) => *arguments,
    };
    let settings = settings::load_application_settings(arguments)?;
    let login = settings.login;
    let (mut application, mut application_events) = build(settings).await?;
    if !login {
        connect_mcp_servers(&mut application);
    }
    match &application.mode {
        Mode::Cli(prompt) => {
            let prompt = prompt.clone();
            run_single_prompt(
                &mut application,
                &mut application_events,
                prompt,
                &mut output,
            )
            .await
        }
        Mode::Tui => {
            tui::run_interactive(
                application,
                application_events,
                create_terminal_resources,
                login,
            )
            .await
        }
    }
}

pub enum ApplicationEvent {
    Ux(UxEvent),
    Provider(ProviderEvent),
    Mcp(McpEvent),
}

pub enum UxEvent {
    MessageSubmitted(String),
    ResponseAbortRequested,
    ExitRequested,
    LoginCancelRequested,
    LoginInputSubmitted(String),
    SessionStartRequested,
    ModelSelected { provider: String, model: String },
    PromptSelected { name: String },
}

pub enum ProviderEvent {
    ContextResolved {
        selection: providers::ModelSelection,
        budget: u64,
    },
    LoginMessage(String),
    LoginSucceeded,
    LoginFailed(String),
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
        prompt_tokens: u64,
        completion_tokens: u64,
        cached_tokens: u64,
        usage_available: bool,
        cost: Option<f64>,
    },
    ToolResult {
        id: u64,
        call_id: String,
        result: Result<ToolOutput, String>,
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
    ToolRecordingFailed {
        id: u64,
        error: ApplicationError,
    },
}

pub enum McpEvent {
    ConnectionFinished {
        attempt: uuid::Uuid,
        result: Result<crate::mcp::Servers, ApplicationError>,
    },
    RecordingFailed(String),
}

impl ProviderEvent {
    fn get_id(&self) -> Option<u64> {
        match self {
            Self::TextDelta { id, .. }
            | Self::ThinkingDelta { id, .. }
            | Self::ResponseCompleted { id, .. }
            | Self::ToolResult { id, .. }
            | Self::RequestFailed { id, .. }
            | Self::RetryScheduled { id, .. }
            | Self::RetriesExhausted { id, .. }
            | Self::ToolRecordingFailed { id, .. } => Some(*id),
            _ => None,
        }
    }
}

pub type ApplicationEvents = mpsc::UnboundedReceiver<ApplicationEvent>;
pub(crate) type ApplicationEventSender = mpsc::UnboundedSender<ApplicationEvent>;

#[derive(Clone, Copy)]
pub(crate) enum McpStatus {
    Ready,
    Connecting(Instant),
    Failed,
}

pub(crate) struct DisplayStatus {
    pub prompt_name: String,
    pub session_start: String,
    pub tool_count: usize,
    pub model: String,
    pub statistics: crate::sessions::Statistics,
    pub context_budget: Option<u64>,
    pub response_started: Option<Instant>,
    pub mcp: McpStatus,
}

pub(crate) enum Update {
    Status(DisplayStatus),
    MessageAdded(Message),
    ResponseCompleted {
        calls: Vec<ToolCall>,
    },
    Retry(String),
    ResponseFailed(Option<String>),
    ResponseAborted,
    ResponseStarted,
    TextAdded(String),
    ThinkingAdded(String),
    SessionStarted {
        message: Message,
        prefill: Option<String>,
    },
    TurnCompleted,
    TurnStopped,
    SubmissionRejected(String),
    LoginMessage(String),
    LoginFinished,
    LoginFailed(String),
}

#[derive(Debug)]
pub enum ApplicationError {
    Arguments(String),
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
    model: String,
    task: Option<tokio::task::JoinHandle<()>>,
    started: Instant,
    pending_tools: std::collections::VecDeque<ToolCall>,
    active_tool_id: Option<String>,
}

pub struct Application {
    pub(crate) session: Session,
    next_turn_id: u64,
    pub(crate) hotkeys: crate::settings::Hotkeys,
    pub(crate) models: Vec<(
        providers::ModelSelection,
        Option<crate::settings::ThinkingLevel>,
    )>,
    active_turn: Option<ActiveTurn>,
    pub(crate) event_sender: ApplicationEventSender,
    provider_worker: providers::ProviderWorker,
    pub(crate) state_directory: std::path::PathBuf,
    pub(crate) working_directory: std::path::PathBuf,
    pub(crate) mode: Mode,
    login: bool,
    updates: Vec<Update>,
    pub(crate) clipboard_command: Option<Vec<String>>,
    pub(crate) editor: Option<String>,
    mcp: crate::mcp::Mcp,
    pub(crate) tools: crate::tools::Tools,
    record: bool,
    pub(crate) resumed_session: bool,
}

impl Application {
    pub(crate) fn get_mcp_servers(&self) -> Option<&crate::mcp::Servers> {
        self.mcp.get_servers()
    }

    pub(crate) fn get_mcp_status(&self) -> McpStatus {
        match self.mcp.get_status() {
            crate::mcp::Status::Ready => McpStatus::Ready,
            crate::mcp::Status::Connecting(started) => McpStatus::Connecting(started),
            crate::mcp::Status::Failed => McpStatus::Failed,
        }
    }

    pub(crate) fn get_display_status(&self) -> DisplayStatus {
        let thinking = self
            .models
            .iter()
            .find(|(selection, _)| *selection == self.session.selection)
            .expect("selected model is configured")
            .1
            .map_or_else(String::new, |level| {
                format!(" {}", level.as_provider_value())
            });
        DisplayStatus {
            prompt_name: self.session.get_prompt().name.clone(),
            session_start: self.session.get_start(),
            tool_count: self.session.get_prompt().tools.len()
                + self
                    .get_mcp_servers()
                    .map_or(0, crate::mcp::Servers::count_tools),
            model: format!(
                "{} {}{thinking}",
                self.session.selection.provider, self.session.selection.model
            ),
            statistics: self.session.statistics.clone(),
            context_budget: self.session.get_context_budget(),
            response_started: self.active_turn.as_ref().map(|turn| turn.started),
            mcp: self.get_mcp_status(),
        }
    }
}

impl Drop for Application {
    fn drop(&mut self) {
        if let Some(request) = self
            .active_turn
            .as_ref()
            .and_then(|turn| turn.task.as_ref())
        {
            request.abort();
        }
    }
}

#[doc = "# Errors\nReturns an error if the application cannot be initialized."]
pub async fn build(
    settings: ApplicationSettings,
) -> Result<(Application, ApplicationEvents), ApplicationError> {
    let record = settings.record;
    let resumed_session = settings.selected_session.is_some();
    let mut providers = providers::Providers::build(settings.provider, settings.other_providers)?;
    let session = Session::build(
        &settings.state_directory,
        &settings.working_directory,
        settings.selected_session,
        settings.initial_selection,
        settings.system_prompts,
        settings.selected_prompt,
    )
    .await?;
    if record {
        providers.set_recording_directory(session.get_recording_directory());
    }
    let models = providers.get_models();
    let (event_sender, application_events) = mpsc::unbounded_channel();
    let provider_worker = providers::ProviderWorker::start(providers, event_sender.clone());
    let mut application = Application {
        session,
        next_turn_id: 0,
        hotkeys: settings.hotkeys,
        models,
        active_turn: None,
        provider_worker,
        event_sender,
        state_directory: settings.state_directory,
        working_directory: settings.working_directory.clone(),
        clipboard_command: settings.clipboard_command,
        editor: settings.editor,
        mcp: crate::mcp::Mcp::new(settings.mcp_servers, settings.working_directory.clone()),
        tools: crate::tools::Tools::new(settings.webpage_proxy, settings.working_directory),
        record,
        resumed_session,
        mode: settings.mode,
        login: false,
        updates: Vec::new(),
    };
    refresh_context_budget(&mut application)?;
    Ok((application, application_events))
}

pub(crate) fn start_login(application: &mut Application) -> Result<(), ApplicationError> {
    application
        .provider_worker
        .send(providers::Command::Login {
            state_directory: application.state_directory.clone(),
            clipboard_command: application.clipboard_command.clone(),
        })?;
    application.login = true;
    Ok(())
}

pub(crate) fn stop_interactive(application: &mut Application) {
    if let Some(request) = application
        .active_turn
        .as_mut()
        .and_then(|turn| turn.task.take())
    {
        request.abort();
    }
    application.login = false;
}

pub(crate) fn connect_mcp_servers(application: &mut Application) {
    let prompt = application.session.get_prompt();
    application.mcp.connect(
        &prompt.mcp_servers,
        &prompt.tools,
        application
            .record
            .then(|| application.session.get_recording_directory()),
        &application.event_sender,
    );
}

pub(crate) async fn run_single_prompt(
    application: &mut Application,
    application_events: &mut ApplicationEvents,
    prompt: String,
    output: &mut impl Write,
) -> Result<(), ApplicationError> {
    while matches!(
        application.mcp.get_status(),
        crate::mcp::Status::Connecting(_)
    ) {
        let event = application_events
            .recv()
            .await
            .expect("the application holds an event sender");
        apply_event(application, event).await?;
    }
    submit_message(application, prompt)?;
    let result = run_single_prompt_loop(application, application_events).await;
    if let Some(request) = application
        .active_turn
        .as_mut()
        .and_then(|turn| turn.task.take())
    {
        request.abort();
    }
    let response = result?;
    output
        .write_all(response.as_bytes())
        .map_err(|error| ApplicationError::Output(format!("Failed to write response: {error}")))?;
    if !response.ends_with('\n') {
        writeln!(output).map_err(|error| {
            ApplicationError::Output(format!("Failed to write response: {error}"))
        })?;
    }
    Ok(())
}

pub(crate) async fn run_interactive_application(
    application: &mut Application,
    events: &mut ApplicationEvents,
    updates: mpsc::UnboundedSender<Update>,
) -> Result<(), ApplicationError> {
    loop {
        let event = events
            .recv()
            .await
            .expect("the application holds an event sender");
        let is_delta = matches!(
            &event,
            ApplicationEvent::Provider(
                ProviderEvent::TextDelta { .. } | ProviderEvent::ThinkingDelta { .. }
            )
        );
        let exit = apply_event(application, event).await?;
        if !is_delta
            && updates
                .send(Update::Status(application.get_display_status()))
                .is_err()
        {
            return Ok(());
        }
        for update in application.updates.drain(..) {
            if updates.send(update).is_err() {
                return Ok(());
            }
        }
        if exit {
            return Ok(());
        }
    }
}

async fn start_session(
    application: &mut Application,
    prompt_name: Option<&str>,
) -> Result<(), ApplicationError> {
    let retry = matches!(application.mcp.get_status(), crate::mcp::Status::Failed)
        && prompt_name.is_none_or(|name| name == application.session.get_prompt().name);
    if retry {
        connect_mcp_servers(application);
        return Ok(());
    }
    if let Some(start) = application.session.start_session(prompt_name).await? {
        refresh_context_budget(application)?;
        if application.record {
            application
                .provider_worker
                .send(providers::Command::SetRecordingDirectory(
                    application.session.get_recording_directory(),
                ))?;
        }
        let last_response = match start {
            SessionStart::CurrentPrompt { last_response } => {
                if application.record {
                    application.mcp.set_recording_directory(
                        &application.session.get_recording_directory(),
                        &application.event_sender,
                    )?;
                }
                last_response
            }
            SessionStart::DifferentPrompt { last_response } => {
                connect_mcp_servers(application);
                last_response
            }
        };
        let message = match application
            .session
            .history
            .first()
            .expect("a session has a system message")
        {
            SessionRecord::SystemMessage { content, .. } => Message::System(content.clone()),
            _ => unreachable!("a session starts with a system message"),
        };
        queue_update(
            application,
            Update::SessionStarted {
                message,
                prefill: last_response,
            },
        );
    }
    Ok(())
}

fn queue_update(application: &mut Application, update: Update) {
    if !matches!(application.mode, Mode::Cli(_)) {
        application.updates.push(update);
    }
}

fn record_tool_result(
    application: &mut Application,
    call_id: String,
    result: Result<ToolOutput, String>,
) -> Result<(), ApplicationError> {
    let result = result.map(Into::into);
    let update = if matches!(application.mode, Mode::Cli(_)) {
        None
    } else {
        Some(Update::MessageAdded(Message::ToolResult {
            call_id: call_id.clone(),
            result: result.clone(),
        }))
    };
    application.session.record_tool_result(call_id, result)?;
    if let Some(update) = update {
        application.updates.push(update);
    }
    Ok(())
}

fn complete_turn(application: &mut Application) {
    application.active_turn = None;
    queue_update(application, Update::TurnCompleted);
}

fn is_active_turn(application: &Application, id: u64) -> bool {
    application
        .active_turn
        .as_ref()
        .is_some_and(|turn| turn.id == id)
}

fn submit_message(application: &mut Application, content: String) -> Result<(), ApplicationError> {
    if application.get_mcp_servers().is_none() {
        return Err(ApplicationError::Tool(
            "MCP servers are not ready".to_owned(),
        ));
    }
    let update = if matches!(application.mode, Mode::Cli(_)) {
        None
    } else {
        Some(Update::MessageAdded(Message::User {
            content: content.clone(),
            provider: application.session.selection.provider.clone(),
            model: application.session.selection.model.clone(),
        }))
    };
    let messages = application.session.prepare_user_request(content)?;
    if let Some(update) = update {
        application.updates.push(update);
    }
    queue_update(application, Update::ResponseStarted);
    let id = application.next_turn_id;
    application.next_turn_id = application.next_turn_id.wrapping_add(1);
    application.active_turn = Some(ActiveTurn {
        id,
        provider: application.session.selection.provider.clone(),
        model: application.session.selection.model.clone(),
        task: None,
        started: Instant::now(),
        pending_tools: std::collections::VecDeque::new(),
        active_tool_id: None,
    });
    start_response(application, messages)?;
    Ok(())
}

fn start_response(
    application: &mut Application,
    messages: Vec<Message>,
) -> Result<(), ApplicationError> {
    let turn = application
        .active_turn
        .as_ref()
        .expect("a response has an active turn");
    let session_identifier = application.session.get_identifier().to_owned();
    let mut available_tools = tools::describe_tools(&application.session.get_prompt().tools);
    available_tools.extend(
        application
            .get_mcp_servers()
            .expect("an active response has connected MCP servers")
            .describe_tools(),
    );
    let request = providers::ModelRequest {
        provider: turn.provider.clone(),
        model: turn.model.clone(),
        messages,
        tools: available_tools,
        session_identifier,
        id: turn.id,
    };
    application
        .provider_worker
        .send(providers::Command::Request(request))
}

fn abort_response(application: &mut Application) -> Result<(), ApplicationError> {
    let Some(turn) = application.active_turn.take() else {
        return Ok(());
    };
    if let Some(task) = turn.task {
        task.abort();
    }
    application
        .provider_worker
        .send(providers::Command::Cancel)?;
    if let Some(call_id) = turn.active_tool_id {
        for call_id in
            std::iter::once(call_id).chain(turn.pending_tools.into_iter().map(|call| call.id))
        {
            record_tool_result(
                application,
                call_id,
                Err("The tool call was interrupted. Side effects are unknown.".to_owned()),
            )?;
        }
    } else {
        application.session.mark_response_aborted()?;
        queue_update(application, Update::ResponseAborted);
    }
    queue_update(application, Update::TurnStopped);
    Ok(())
}

fn start_next_tool(application: &mut Application) {
    let call = application
        .active_turn
        .as_mut()
        .expect("a tool has an active turn")
        .pending_tools
        .pop_front()
        .expect("a pending tool is available");
    let active_turn = application
        .active_turn
        .as_mut()
        .expect("a tool has an active turn");
    active_turn.active_tool_id = Some(call.id.clone());
    let turn = active_turn.id;
    let event_sender = application.event_sender.clone();
    let is_allowed = application.session.get_prompt().tools.contains(&call.name);
    let selected_tool = application
        .get_mcp_servers()
        .expect("an active response has connected MCP servers")
        .select_tool(&call.name);
    let tools = application.tools.clone();
    let request = tokio::spawn(async move {
        let outcome = match selected_tool {
            Some(tool) => tool.call(&call.arguments).await,
            None if is_allowed => Ok(tools.execute(&call.name, &call.arguments).await),
            None => Ok(Err(
                "Error: tool unavailable for selected system prompt".to_owned()
            )),
        };
        let result = match outcome {
            Ok(result) => result,
            Err(error) => {
                let _ = event_sender.send(ApplicationEvent::Provider(
                    ProviderEvent::ToolRecordingFailed { id: turn, error },
                ));
                return;
            }
        };
        let _ = event_sender.send(ApplicationEvent::Provider(ProviderEvent::ToolResult {
            id: turn,
            call_id: call.id,
            result,
        }));
    });
    application
        .active_turn
        .as_mut()
        .expect("a tool has an active turn")
        .task = Some(request);
}

fn fail_turn(
    application: &mut Application,
    error: ApplicationError,
    cost: Option<f64>,
) -> Result<(), ApplicationError> {
    application.active_turn = None;
    if matches!(error, ApplicationError::Recording(_)) || matches!(application.mode, Mode::Cli(_)) {
        application.session.fail_response(None, cost)?;
        queue_update(application, Update::ResponseFailed(None));
        return Err(error);
    }
    let message = format!("Request failed: {error}");
    application
        .session
        .fail_response(Some(message.clone()), cost)?;
    queue_update(application, Update::ResponseFailed(Some(message)));
    queue_update(application, Update::TurnStopped);
    Ok(())
}

fn fail_model_request(
    application: &mut Application,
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
    fail_turn(application, error, cost)
}

fn finish_model_retries(
    application: &mut Application,
    explanation: &str,
    retries: usize,
    cost: Option<f64>,
) -> Result<(), ApplicationError> {
    application.active_turn = None;
    let message = application
        .session
        .finish_exhausted_request(explanation, retries, cost)?;
    if matches!(application.mode, Mode::Cli(_)) {
        return Err(ApplicationError::Provider(message));
    }
    queue_update(application, Update::ResponseFailed(Some(message)));
    queue_update(application, Update::TurnStopped);
    Ok(())
}

fn complete_model_response(
    application: &mut Application,
    calls: Vec<ToolCall>,
    provider_output: Vec<serde_json::Value>,
    statistics: ResponseStatistics,
) -> Result<(), ApplicationError> {
    let active_turn = application
        .active_turn
        .as_mut()
        .expect("the response belongs to an active turn");
    active_turn.task = None;
    let Some(calls) = application
        .session
        .complete_response(calls, provider_output, statistics)?
    else {
        return Ok(());
    };
    if !matches!(application.mode, Mode::Cli(_)) {
        application.updates.push(Update::ResponseCompleted {
            calls: calls.clone(),
        });
    }
    if application.session.take_context_budget_retry() {
        application
            .provider_worker
            .send(providers::Command::ContextBudget(
                application.session.selection.clone(),
            ))?;
    }
    if calls.is_empty() {
        complete_turn(application);
        return Ok(());
    }
    application
        .active_turn
        .as_mut()
        .expect("the response belongs to an active turn")
        .pending_tools = calls.into();
    start_next_tool(application);
    Ok(())
}

fn complete_tool_call(
    application: &mut Application,
    call_id: String,
    result: Result<ToolOutput, String>,
) -> Result<(), ApplicationError> {
    let turn = application
        .active_turn
        .as_mut()
        .expect("the result belongs to an active turn");
    if turn.active_tool_id.as_deref() != Some(&call_id) {
        return Ok(());
    }
    turn.task = None;
    record_tool_result(application, call_id, result)?;
    let turn = application
        .active_turn
        .as_mut()
        .expect("the result belongs to an active turn");
    turn.active_tool_id = None;
    let has_pending_tools = !turn.pending_tools.is_empty();
    if has_pending_tools {
        start_next_tool(application);
        return Ok(());
    }
    let messages = application.session.prepare_model_request();
    queue_update(application, Update::ResponseStarted);
    start_response(application, messages)?;
    Ok(())
}

fn finish_mcp_connection(
    application: &mut Application,
    attempt: uuid::Uuid,
    result: Result<crate::mcp::Servers, ApplicationError>,
) -> Result<(), ApplicationError> {
    let directory = application
        .record
        .then(|| application.session.get_recording_directory());
    let Some(error) = application.mcp.finish_connection(
        attempt,
        result,
        directory.as_deref(),
        &application.event_sender,
    )?
    else {
        return Ok(());
    };
    if matches!(application.mode, Mode::Cli(_)) {
        return Err(error);
    }
    let message = error.to_string();
    application
        .session
        .record_application_error(message.clone())?;
    queue_update(
        application,
        Update::MessageAdded(Message::ApplicationError(message)),
    );
    Ok(())
}

fn refresh_context_budget(application: &mut Application) -> Result<(), ApplicationError> {
    application.session.reset_context_budget();
    application
        .provider_worker
        .send(providers::Command::ContextBudget(
            application.session.selection.clone(),
        ))
}

fn select_model(
    application: &mut Application,
    selection: providers::ModelSelection,
) -> Result<(), ApplicationError> {
    application.session.selection = selection;
    refresh_context_budget(application)
}

fn finish_provider_login(application: &mut Application) {
    application.login = false;
    queue_update(application, Update::LoginFinished);
    connect_mcp_servers(application);
}

fn fail_login(application: &mut Application, error: String) {
    application.login = false;
    queue_update(application, Update::LoginFailed(error));
}

async fn apply_event(
    application: &mut Application,
    event: ApplicationEvent,
) -> Result<bool, ApplicationError> {
    let exit = match event {
        ApplicationEvent::Ux(event) => apply_ux_event(application, event).await?,
        ApplicationEvent::Provider(event) => {
            apply_provider_event(application, event)?;
            false
        }
        ApplicationEvent::Mcp(event) => {
            apply_mcp_event(application, event)?;
            false
        }
    };
    Ok(exit)
}

async fn apply_ux_event(
    application: &mut Application,
    event: UxEvent,
) -> Result<bool, ApplicationError> {
    match event {
        UxEvent::MessageSubmitted(message) if application.get_mcp_servers().is_none() => {
            queue_update(application, Update::SubmissionRejected(message));
        }
        UxEvent::MessageSubmitted(message) => submit_message(application, message)?,
        UxEvent::ResponseAbortRequested => abort_response(application)?,
        UxEvent::ExitRequested => return Ok(true),
        UxEvent::SessionStartRequested if application.active_turn.is_none() => {
            start_session(application, None).await?;
        }
        UxEvent::PromptSelected { name } if application.active_turn.is_none() => {
            start_session(application, Some(&name)).await?;
        }
        UxEvent::LoginCancelRequested => {
            application
                .provider_worker
                .send(providers::Command::Cancel)?;
            finish_provider_login(application);
        }
        UxEvent::LoginInputSubmitted(input) if application.login => {
            application
                .provider_worker
                .send(providers::Command::LoginInput(input))?;
        }
        UxEvent::ModelSelected { provider, model } => {
            select_model(application, providers::ModelSelection { provider, model })?;
        }
        _ => {}
    }
    Ok(false)
}

fn apply_provider_event(
    application: &mut Application,
    event: ProviderEvent,
) -> Result<(), ApplicationError> {
    if let Some(turn) = event.get_id()
        && !is_active_turn(application, turn)
    {
        return Ok(());
    }
    match event {
        ProviderEvent::ContextResolved { selection, budget } => {
            application
                .session
                .resolve_context_budget(&selection, budget);
        }
        ProviderEvent::LoginMessage(message) if application.login => {
            queue_update(application, Update::LoginMessage(message));
        }
        ProviderEvent::LoginSucceeded if application.login => {
            finish_provider_login(application);
        }
        ProviderEvent::LoginFailed(error) if application.login => {
            fail_login(application, error);
        }
        ProviderEvent::TextDelta { content, .. } => {
            application.session.append_response_text(&content);
            queue_update(application, Update::TextAdded(content));
        }
        ProviderEvent::ThinkingDelta { content, .. } => {
            application.session.append_response_thinking(&content);
            queue_update(application, Update::ThinkingAdded(content));
        }
        ProviderEvent::ResponseCompleted {
            calls,
            provider_output,
            prompt_tokens,
            completion_tokens,
            cached_tokens,
            usage_available,
            cost,
            ..
        } => {
            let response_time = application
                .active_turn
                .as_ref()
                .expect("the response belongs to an active turn")
                .started
                .elapsed();
            complete_model_response(
                application,
                calls,
                provider_output,
                ResponseStatistics {
                    prompt_tokens,
                    completion_tokens,
                    cached_tokens,
                    usage_available,
                    response_time: Some(response_time),
                    cost: cost.filter(|value| value.is_finite() && *value >= 0.0),
                },
            )?;
        }
        ProviderEvent::ToolResult {
            call_id, result, ..
        } => {
            complete_tool_call(application, call_id, result)?;
        }
        ProviderEvent::RequestFailed { error, .. } => {
            fail_model_request(application, error)?;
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
            application.session.record_retry(message.clone(), cost)?;
            queue_update(application, Update::Retry(message));
            queue_update(application, Update::ResponseStarted);
        }
        ProviderEvent::RetriesExhausted {
            explanation,
            retries,
            cost,
            ..
        } => {
            finish_model_retries(application, &explanation, retries, cost)?;
        }
        ProviderEvent::ToolRecordingFailed { error, .. } => {
            fail_turn(application, error, None)?;
        }
        _ => {}
    }
    Ok(())
}

fn apply_mcp_event(application: &mut Application, event: McpEvent) -> Result<(), ApplicationError> {
    match event {
        McpEvent::ConnectionFinished { attempt, result } => {
            finish_mcp_connection(application, attempt, result)?;
        }
        McpEvent::RecordingFailed(message) => {
            return Err(ApplicationError::Recording(message));
        }
    }
    Ok(())
}

async fn run_single_prompt_loop(
    application: &mut Application,
    application_events: &mut ApplicationEvents,
) -> Result<String, ApplicationError> {
    while application.active_turn.is_some() {
        let tool_running = application
            .active_turn
            .as_ref()
            .is_some_and(|turn| turn.active_tool_id.is_some());
        if !tool_running {
            let event = application_events
                .recv()
                .await
                .expect("the application holds an event sender");
            apply_event(application, event).await?;
            continue;
        }
        let request = application
            .active_turn
            .as_mut()
            .and_then(|turn| turn.task.as_mut())
            .expect("an active tool has an active request");
        let request_identifier = request.id();
        if let Err(error) = request.await {
            if error.is_panic() {
                std::panic::resume_unwind(error.into_panic());
            }
            panic!("active request was cancelled unexpectedly: {error}");
        }
        while let Ok(event) = application_events.try_recv() {
            apply_event(application, event).await?;
            if application
                .active_turn
                .as_ref()
                .and_then(|turn| turn.task.as_ref())
                .is_none_or(|request| request.id() != request_identifier)
            {
                break;
            }
        }
        if application.active_turn.as_ref().is_some_and(|turn| {
            turn.active_tool_id.is_some()
                && turn
                    .task
                    .as_ref()
                    .is_some_and(|request| request.id() == request_identifier)
        }) {
            panic!("request ended without completing its work");
        }
    }
    Ok(application
        .session
        .get_final_response()
        .expect("completed conversation has a final model response")
        .to_owned())
}
