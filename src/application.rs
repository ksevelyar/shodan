use std::{
    error::Error,
    fmt,
    io::{self, Write},
    time::Duration,
};

use futures_util::{Stream, future::Either};
use ratatui::backend::Backend;
use tokio::{sync::mpsc, time::Instant};

use crate::{
    cli::{self, CommandLine},
    interface::{
        self, DisplayStatus, McpStatus, Message, ResponseDelta, ResponseOutcome, TerminalMode,
        TurnOutcome, Update, UxEvent,
    },
    providers,
    sessions::{ResponseStatistics, Session},
    settings::{self, ApplicationSettings, Mode},
    tools::{ToolCall, ToolOutput},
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
    let mode = settings.mode.clone();
    let (mut application, application_events) = build(settings).await?;
    if !login {
        configure_tools(&mut application)?;
    }
    run_interface(
        application,
        application_events,
        create_terminal_resources,
        mode,
        login,
        &mut output,
    )
    .await
}

async fn run_interface<BackendType, EventSource>(
    mut application: Application,
    mut application_events: ApplicationEvents,
    create_terminal_resources: impl FnOnce() -> (BackendType, EventSource, TerminalMode),
    mode: Mode,
    login: bool,
    output: &mut impl Write,
) -> Result<(), ApplicationError>
where
    BackendType: Backend + Send + 'static,
    BackendType::Error: Send + Sync + 'static,
    EventSource: Stream<Item = io::Result<crossterm::event::Event>> + Unpin + Send + 'static,
{
    if login {
        start_login(&mut application)?;
    }
    let event_sender = application.event_sender.clone();
    let (update_sender, updates) = mpsc::unbounded_channel();
    let ui = match mode {
        Mode::Tui => {
            let display = interface::Display {
                messages: interface::build_display_messages(&application.session.history),
                status: application.get_display_status(),
            };
            let settings = interface::TuiSettings {
                hotkeys: application.hotkeys.clone(),
                working_directory: application.working_directory.clone(),
                state_directory: application.state_directory.clone(),
                editor: application.editor.clone(),
                clipboard_command: application.clipboard_command.clone(),
                resumed_session: application.resumed_session,
                login,
            };
            Either::Left(interface::run_tui(
                create_terminal_resources,
                display,
                settings,
                event_sender,
                updates,
            ))
        }
        Mode::SinglePrompt { prompt, benchmark } => Either::Right(interface::run_single_prompt(
            prompt,
            benchmark,
            application.mcp_status.clone(),
            event_sender,
            updates,
            output,
        )),
    };
    let mut tasks = tokio::task::JoinSet::new();
    tasks.spawn(async move {
        run_events(&mut application, &mut application_events, update_sender).await
    });
    tokio::pin!(ui);
    tokio::select! {
        result = tasks.join_next() => {
            let ui_result = ui.await;
            match result.expect("the application task is running") {
                Ok(result) => result.and(ui_result),
                Err(error) if error.is_panic() => std::panic::resume_unwind(error.into_panic()),
                Err(error) => Err(ApplicationError::Output(format!("Application task failed: {error}"))),
            }
        },
        result = &mut ui => result,
    }
}

pub enum ApplicationEvent {
    Ux(UxEvent),
    Provider(ProviderEvent),
    Tool(ToolEvent),
}

pub enum ProviderEvent {
    ContextResolved {
        provider: String,
        model: String,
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

pub enum ToolEvent {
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
            _ => None,
        }
    }
}

pub type ApplicationEvents = mpsc::UnboundedReceiver<ApplicationEvent>;
pub(crate) type ApplicationEventSender = mpsc::UnboundedSender<ApplicationEvent>;

#[derive(Clone, Debug)]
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
    model: settings::Model,
    aborted: bool,
}

pub struct Application {
    session: Session,
    next_turn_id: u64,
    hotkeys: crate::settings::Hotkeys,
    models: Vec<(String, settings::Model)>,
    active_turn: Option<ActiveTurn>,
    event_sender: ApplicationEventSender,
    provider_worker: providers::ProviderWorker,
    state_directory: std::path::PathBuf,
    working_directory: std::path::PathBuf,
    login: bool,
    updates: Vec<Update>,
    clipboard_command: Option<Vec<String>>,
    editor: Option<String>,
    tools: crate::tools::ToolsWorker,
    mcp_status: McpStatus,
    mcp_tools: Vec<serde_json::Value>,
    resumed_session: bool,
}

impl Application {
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

#[doc = "# Errors\nReturns an error if the application cannot be initialized."]
pub async fn build(
    settings: ApplicationSettings,
) -> Result<(Application, ApplicationEvents), ApplicationError> {
    let record = settings.record;
    let resumed_session = settings.selected_session.is_some();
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
    let providers = providers::Providers::build(settings.provider, settings.other_providers)?;
    let session = Session::build(
        &settings.state_directory,
        &settings.working_directory,
        settings.selected_session,
        settings.initial_provider,
        settings.initial_model,
        settings.system_prompts,
        settings.selected_prompt,
    )
    .await?;
    let (event_sender, application_events) = mpsc::unbounded_channel();
    let provider_worker = providers::ProviderWorker::start(
        providers,
        record.then(|| settings.state_directory.join("recordings")),
        event_sender.clone(),
    );
    let tools = crate::tools::ToolsWorker::start(
        settings.webpage_proxy,
        settings.working_directory.clone(),
        settings.mcp_servers,
        record.then(|| settings.state_directory.join("recordings")),
        event_sender.clone(),
    );
    let mut application = Application {
        session,
        next_turn_id: 0,
        hotkeys: settings.hotkeys,
        models,
        active_turn: None,
        event_sender,
        provider_worker,
        state_directory: settings.state_directory,
        working_directory: settings.working_directory.clone(),
        clipboard_command: settings.clipboard_command,
        editor: settings.editor,
        tools,
        mcp_status: McpStatus::Ready,
        mcp_tools: Vec::new(),
        resumed_session,
        login: false,
        updates: Vec::new(),
    };
    refresh_context_budget(&mut application)?;
    Ok((application, application_events))
}

fn start_login(application: &mut Application) -> Result<(), ApplicationError> {
    application
        .provider_worker
        .send(providers::Command::Login {
            state_directory: application.state_directory.clone(),
            clipboard_command: application.clipboard_command.clone(),
        })?;
    application.login = true;
    Ok(())
}

fn configure_tools(application: &mut Application) -> Result<(), ApplicationError> {
    let prompt = application.session.get_prompt();
    application.tools.send(crate::tools::Command::Configure {
        session_id: application.session.get_identifier().to_owned(),
        builtin_tools: prompt.tools.clone(),
        mcp_servers: prompt.mcp_servers.clone(),
    })?;
    application.mcp_tools.clear();
    application.mcp_status = if prompt.mcp_servers.is_empty() {
        McpStatus::Ready
    } else {
        McpStatus::Connecting(Instant::now())
    };
    Ok(())
}

async fn run_events(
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
        let result = apply_event(application, event).await;
        if let Err(error) = &result {
            if application.active_turn.is_some() {
                fail_active_turn(application, error.clone());
            }
            application.updates.push(Update::Fatal(error.clone()));
        }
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
        if result? {
            return Ok(());
        }
    }
}

async fn start_session(
    application: &mut Application,
    prompt_name: Option<&str>,
) -> Result<(), ApplicationError> {
    let retry = matches!(&application.mcp_status, McpStatus::Failed(_))
        && prompt_name.is_none_or(|name| name == application.session.get_prompt().name);
    if retry {
        configure_tools(application)?;
        return Ok(());
    }
    if let Some(start) = application.session.start_session(prompt_name).await? {
        refresh_context_budget(application)?;
        configure_tools(application)?;
        let messages = interface::build_display_messages(&application.session.history);
        application.updates.push(Update::SessionStarted {
            messages,
            prefill: start.last_response,
        });
    }
    Ok(())
}

fn queue_response_start(application: &mut Application) {
    application
        .updates
        .push(Update::MessageAdded(Message::ModelResponse {
            content: String::new(),
            thinking: String::new(),
            tool_calls: Vec::new(),
        }));
}

fn queue_interrupted_response(application: &mut Application, error: Option<String>) {
    application
        .updates
        .push(Update::ResponseFinished(ResponseOutcome::Interrupted {
            error,
        }));
}

fn record_tool_result(
    application: &mut Application,
    call_id: String,
    result: ToolOutput,
) -> Result<(), ApplicationError> {
    application
        .session
        .record_tool_result(call_id.clone(), result.clone())?;
    application
        .updates
        .push(Update::MessageAdded(Message::ToolResult {
            call_id,
            result,
        }));
    Ok(())
}

fn complete_turn(application: &mut Application) {
    application.active_turn = None;
    application.session.finish_turn_measurement();
    let response = application
        .session
        .get_final_response()
        .expect("a completed turn has a final response")
        .to_owned();
    application
        .updates
        .push(Update::TurnFinished(TurnOutcome::Completed {
            response,
            statistics: application.session.statistics.clone(),
        }));
}

fn fail_active_turn(application: &mut Application, error: ApplicationError) {
    application.active_turn = None;
    application.session.finish_turn_measurement();
    application
        .updates
        .push(Update::TurnFinished(TurnOutcome::Failed {
            error,
            statistics: application.session.statistics.clone(),
        }));
}

fn abort_turn(application: &mut Application) {
    application.active_turn = None;
    application.session.finish_turn_measurement();
    application
        .updates
        .push(Update::TurnFinished(TurnOutcome::Aborted));
}

fn is_active_turn(application: &Application, id: u64) -> bool {
    application
        .active_turn
        .as_ref()
        .is_some_and(|turn| turn.id == id)
}

fn submit_message(application: &mut Application, content: String) -> Result<(), ApplicationError> {
    application.session.start_turn_measurement();
    let id = application.next_turn_id;
    application.next_turn_id = application.next_turn_id.wrapping_add(1);
    application.active_turn = Some(ActiveTurn {
        id,
        provider: application.session.provider.clone(),
        model: application.session.model.clone(),
        aborted: false,
    });
    application
        .session
        .record_user_message(content, &application.mcp_tools)?;
    queue_response_start(application);
    start_response(application)?;
    Ok(())
}

fn start_response(application: &mut Application) -> Result<(), ApplicationError> {
    application.session.start_model_response();
    application.session.start_response_measurement();
    let turn = application
        .active_turn
        .as_ref()
        .expect("a response has an active turn");
    let session_identifier = application.session.get_identifier().to_owned();
    let request = providers::ModelRequest {
        provider: turn.provider.clone(),
        model: turn.model.clone(),
        history: application.session.history.clone(),
        session_identifier,
        id: turn.id,
    };
    application
        .provider_worker
        .send(providers::Command::Request(request))
}

fn abort_response(application: &mut Application) -> Result<(), ApplicationError> {
    let Some(turn) = application.active_turn.as_mut() else {
        return Ok(());
    };
    turn.aborted = true;
    let provider_cancel = application.provider_worker.send(providers::Command::Cancel);
    let tools_cancel = application.tools.send(crate::tools::Command::Cancel);
    provider_cancel?;
    tools_cancel?;
    if application.session.has_active_response() {
        application.session.mark_response_aborted()?;
        queue_interrupted_response(application, Some("Request was aborted".to_owned()));
        abort_turn(application);
    }
    Ok(())
}

fn fail_turn(
    application: &mut Application,
    error: ApplicationError,
    cost: Option<f64>,
) -> Result<(), ApplicationError> {
    if matches!(error, ApplicationError::Recording(_)) {
        application.session.fail_response(None, cost)?;
        queue_interrupted_response(application, None);
        return Err(error);
    }
    let message = format!("Request failed: {error}");
    application
        .session
        .fail_response(Some(message.clone()), cost)?;
    queue_interrupted_response(application, Some(message));
    fail_active_turn(application, error);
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
    let message = application
        .session
        .finish_exhausted_request(explanation, retries, cost)?;
    queue_interrupted_response(application, Some(message.clone()));
    fail_active_turn(application, ApplicationError::Provider(message));
    Ok(())
}

fn complete_model_response(
    application: &mut Application,
    calls: Vec<ToolCall>,
    provider_output: Vec<serde_json::Value>,
    statistics: ResponseStatistics,
) -> Result<(), ApplicationError> {
    let Some(calls) = application
        .session
        .complete_response(calls, provider_output, statistics)?
    else {
        return Ok(());
    };
    application
        .updates
        .push(Update::ResponseFinished(ResponseOutcome::Completed {
            calls: calls.clone(),
        }));
    if application.session.take_context_budget_retry() {
        application
            .provider_worker
            .send(providers::Command::ContextBudget {
                provider: application.session.provider.clone(),
                model: application.session.model.name.clone(),
            })?;
    }
    if calls.is_empty() {
        complete_turn(application);
        return Ok(());
    }
    let turn = application
        .active_turn
        .as_ref()
        .expect("the response belongs to an active turn");
    application.tools.send(crate::tools::Command::Execute {
        turn_id: turn.id,
        image: turn.model.image,
        calls,
    })
}

fn apply_mcp_configuration(
    application: &mut Application,
    session_id: &str,
    tools: Result<Vec<serde_json::Value>, ApplicationError>,
) -> Result<(), ApplicationError> {
    if session_id != application.session.get_identifier() {
        return Ok(());
    }
    match tools {
        Ok(tools) => {
            application.mcp_tools = tools;
            application.mcp_status = McpStatus::Ready;
        }
        Err(error) => {
            application.mcp_status = McpStatus::Failed(error.clone());
            let message = error.to_string();
            application
                .session
                .record_application_error(message.clone())?;
            application
                .updates
                .push(Update::MessageAdded(Message::ApplicationError(message)));
        }
    }
    Ok(())
}

fn refresh_context_budget(application: &mut Application) -> Result<(), ApplicationError> {
    application.session.reset_context_budget();
    application
        .provider_worker
        .send(providers::Command::ContextBudget {
            provider: application.session.provider.clone(),
            model: application.session.model.name.clone(),
        })
}

fn select_model(
    application: &mut Application,
    provider: String,
    model: &str,
) -> Result<(), ApplicationError> {
    let selected = application
        .models
        .iter()
        .find(|(name, configured)| name == &provider && configured.name == model)
        .expect("selected model is configured")
        .1
        .clone();
    application.session.provider = provider;
    application.session.model = selected;
    refresh_context_budget(application)
}

fn finish_provider_login(application: &mut Application) -> Result<(), ApplicationError> {
    application.login = false;
    application.updates.push(Update::LoginFinished);
    configure_tools(application)
}

fn fail_login(application: &mut Application, error: String) {
    application.login = false;
    application.updates.push(Update::LoginFailed(error));
}

async fn apply_event(
    application: &mut Application,
    event: ApplicationEvent,
) -> Result<bool, ApplicationError> {
    match event {
        ApplicationEvent::Ux(event) => apply_ux_event(application, event).await,
        ApplicationEvent::Provider(event) => {
            apply_provider_event(application, event)?;
            Ok(false)
        }
        ApplicationEvent::Tool(event) => {
            apply_tool_event(application, event)?;
            Ok(false)
        }
    }
}

async fn apply_ux_event(
    application: &mut Application,
    event: UxEvent,
) -> Result<bool, ApplicationError> {
    match event {
        UxEvent::MessageSubmitted(message) => submit_message(application, message)?,
        UxEvent::ResponseAbortRequested => abort_response(application)?,
        UxEvent::ExitRequested => return Ok(true),
        UxEvent::SessionStartRequested => {
            if application.active_turn.is_none() {
                start_session(application, None).await?;
            }
            application.updates.push(Update::SessionRequestFinished);
        }
        UxEvent::PromptSelected { name } => {
            if application.active_turn.is_none() {
                start_session(application, Some(&name)).await?;
            }
            application.updates.push(Update::SessionRequestFinished);
        }
        UxEvent::LoginCancelRequested => {
            application
                .provider_worker
                .send(providers::Command::Cancel)?;
            finish_provider_login(application)?;
        }
        UxEvent::LoginInputSubmitted(input) if application.login => {
            application
                .provider_worker
                .send(providers::Command::LoginInput(input))?;
        }
        UxEvent::ModelSelected { provider, model } => {
            select_model(application, provider, &model)?;
        }
        UxEvent::LoginInputSubmitted(_) => {}
    }
    Ok(false)
}

fn apply_provider_event(
    application: &mut Application,
    event: ProviderEvent,
) -> Result<(), ApplicationError> {
    if let ProviderEvent::RequestFailed {
        id,
        error: providers::ProviderError::Recording(message),
    } = &event
        && !is_active_turn(application, *id)
    {
        return Err(ApplicationError::Recording(message.clone()));
    }
    if let Some(turn) = event.get_id()
        && !is_active_turn(application, turn)
    {
        return Ok(());
    }
    match event {
        ProviderEvent::ContextResolved {
            provider,
            model,
            budget,
        } => {
            application
                .session
                .resolve_context_budget(&provider, &model, budget);
        }
        ProviderEvent::LoginMessage(message) if application.login => {
            application.updates.push(Update::LoginMessage(message));
        }
        ProviderEvent::LoginSucceeded if application.login => {
            finish_provider_login(application)?;
        }
        ProviderEvent::LoginFailed(error) if application.login => {
            fail_login(application, error);
        }
        ProviderEvent::TextDelta { content, .. } => {
            application.session.append_response_text(&content);
            application
                .updates
                .push(Update::ResponseDelta(ResponseDelta::Text(content)));
        }
        ProviderEvent::ThinkingDelta { content, .. } => {
            application.session.append_response_thinking(&content);
            application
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
                application,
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
            queue_interrupted_response(application, Some(message));
            queue_response_start(application);
        }
        ProviderEvent::RetriesExhausted {
            explanation,
            retries,
            cost,
            ..
        } => {
            finish_model_retries(application, &explanation, retries, cost)?;
        }
        _ => {}
    }
    Ok(())
}

fn apply_tool_event(
    application: &mut Application,
    event: ToolEvent,
) -> Result<(), ApplicationError> {
    match event {
        ToolEvent::McpConnected { session_id, tools } => {
            apply_mcp_configuration(application, &session_id, tools)?;
        }
        ToolEvent::Failed(error) => return Err(error),
        ToolEvent::ToolResult {
            id,
            call_id,
            result,
        } => {
            if is_active_turn(application, id) {
                record_tool_result(application, call_id, result)?;
            }
        }
        ToolEvent::BatchCompleted { id } => {
            if is_active_turn(application, id) {
                if application
                    .active_turn
                    .as_ref()
                    .is_some_and(|turn| turn.aborted)
                {
                    abort_turn(application);
                } else {
                    queue_response_start(application);
                    start_response(application)?;
                }
            }
        }
    }
    Ok(())
}
