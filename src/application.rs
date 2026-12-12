use std::{error::Error, fmt, io, io::Write};

use crossterm::event::Event;
use futures_util::Stream;
use ratatui::backend::Backend;
use tokio::{sync::mpsc, time::Instant};

use crate::{
    chats,
    events::{self, EventSender},
    interface::{self, build_interface},
    providers,
    sessions::{Session, SessionStart},
    settings::{ApplicationAction, ApplicationSettings, Mode},
};

pub use crate::{
    events::Events,
    interface::{Interface, TerminalMode},
};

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

pub struct Application {
    pub(crate) session: Session,
    pub(crate) hotkeys: crate::settings::Hotkeys,
    pub(crate) providers: providers::Providers,
    pub(crate) turn_provider_and_model: Option<(providers::Provider, crate::settings::Model)>,
    pub(crate) event_sender: EventSender,
    pub(crate) active_request: Option<tokio::task::JoinHandle<()>>,
    pub(crate) response_started: Option<Instant>,
    pub(crate) retry_delays: Vec<std::time::Duration>,
    pub(crate) pending_tool_calls: std::collections::VecDeque<crate::tools::ToolCall>,
    state_directory: std::path::PathBuf,
    pub(crate) mode: Mode,
    pub(crate) pending_authorization: Option<mpsc::UnboundedSender<String>>,
    pub(crate) clipboard_command: Option<Vec<String>>,
    mcp_state: McpState,
    pub(crate) tools: crate::tools::Tools,
    configured_mcp_servers: std::collections::BTreeMap<String, crate::settings::McpServer>,
    record: bool,
    resumed_session: bool,
}

enum McpState {
    Ready {
        servers: crate::mcp::Servers,
    },
    Connecting {
        attempt: uuid::Uuid,
        started: Instant,
        task: tokio::task::JoinHandle<()>,
        recording_directory: Option<std::path::PathBuf>,
    },
    Failed,
}

impl Application {
    pub(crate) fn get_mcp_servers(&self) -> Option<&crate::mcp::Servers> {
        match &self.mcp_state {
            McpState::Ready { servers, .. } => Some(servers),
            McpState::Connecting { .. } | McpState::Failed => None,
        }
    }

    pub(crate) fn get_mcp_status(&self) -> interface::McpStatus {
        match &self.mcp_state {
            McpState::Ready { .. } => interface::McpStatus::Ready,
            McpState::Connecting { started, .. } => interface::McpStatus::Connecting(*started),
            McpState::Failed => interface::McpStatus::Failed,
        }
    }
}

impl Drop for Application {
    fn drop(&mut self) {
        if let Some(request) = &self.active_request {
            request.abort();
        }
        if let McpState::Connecting { task, .. } = &self.mcp_state {
            task.abort();
        }
    }
}

#[doc = "# Errors\nReturns an error if the provider client cannot be initialized."]
pub async fn build(
    settings: ApplicationSettings,
) -> Result<(Application, Events), ApplicationError> {
    let record = settings.record;
    let resumed_session = settings.selected_session.is_some();
    let selection = providers::ModelSelection {
        provider: settings.provider.selection.get_name().to_owned(),
        model: providers::validate_model_selection(&settings.provider)?.to_owned(),
    };
    let mut providers = providers::Providers::build(settings.provider, settings.other_providers)?;
    let mut session = Session::build(
        &settings.state_directory,
        settings.selected_session,
        selection,
        settings.system_prompts,
        settings.selected_prompt,
    )
    .await?;
    if record {
        providers.set_recording_directory(session.get_recording_directory());
    }
    if matches!(settings.mode, Mode::OpenaiLogin) {
        session.messages.clear();
    }
    let (event_sender, background_events) = mpsc::unbounded_channel();
    let mut application = Application {
        session,
        hotkeys: settings.hotkeys,
        providers,
        turn_provider_and_model: None,
        event_sender,
        active_request: None,
        response_started: None,
        retry_delays: settings.retry_delays,
        pending_tool_calls: std::collections::VecDeque::new(),
        state_directory: settings.state_directory,
        clipboard_command: settings.clipboard_command,
        mcp_state: McpState::Ready {
            servers: crate::mcp::Servers::default(),
        },
        tools: crate::tools::Tools::new(settings.webpage_proxy),
        configured_mcp_servers: settings.mcp_servers,
        record,
        resumed_session,
        mode: settings.mode,
        pending_authorization: None,
    };
    application
        .providers
        .refresh_context_budget(&application.session.selection, &application.event_sender);
    Ok((application, background_events))
}

pub(crate) fn connect_mcp_servers(application: &mut Application) {
    if let McpState::Connecting { task, .. } = &application.mcp_state {
        task.abort();
    }
    let prompt = application.session.get_prompt().clone();
    if prompt.mcp_servers.is_empty() {
        application.mcp_state = McpState::Ready {
            servers: crate::mcp::Servers::default(),
        };
        return;
    }
    let configured = application.configured_mcp_servers.clone();
    let recording_directory = application
        .record
        .then(|| application.session.get_recording_directory());
    let directory = recording_directory.clone();
    let sender = application.event_sender.clone();
    let attempt = uuid::Uuid::new_v4();
    let started = Instant::now();
    let task = tokio::spawn(async move {
        let result = crate::mcp::Servers::connect(
            &prompt.mcp_servers,
            &configured,
            &prompt.tools,
            directory.as_deref(),
            sender.clone(),
        )
        .await;
        let _ = sender.send(events::Event::McpConnected { attempt, result });
    });
    application.mcp_state = McpState::Connecting {
        attempt,
        started,
        task,
        recording_directory,
    };
}

#[doc = "# Errors\nReturns an error if the application cannot run."]
pub async fn run<BackendType, EventSource>(
    settings: ApplicationSettings,
    create_terminal_resources: impl FnOnce() -> (BackendType, EventSource, TerminalMode),
) -> Result<(), ApplicationError>
where
    BackendType: Backend,
    BackendType::Error: Send + Sync + 'static,
    EventSource: Stream<Item = io::Result<Event>> + Unpin,
{
    let (mut application, mut background_events) = build(settings).await?;
    if matches!(application.mode, Mode::Interactive) {
        connect_mcp_servers(&mut application);
    }
    match &application.mode {
        Mode::SinglePrompt(prompt) => {
            let prompt = prompt.clone();
            run_single_prompt(&mut application, &mut background_events, prompt).await
        }
        Mode::Interactive | Mode::OpenaiLogin => {
            run_interactive(
                &mut application,
                &mut background_events,
                create_terminal_resources,
            )
            .await
        }
    }
}

async fn run_single_prompt(
    application: &mut Application,
    background_events: &mut Events,
    prompt: String,
) -> Result<(), ApplicationError> {
    let selected = application.session.get_prompt();
    let directory = application
        .record
        .then(|| application.session.get_recording_directory());
    let servers = crate::mcp::Servers::connect(
        &selected.mcp_servers,
        &application.configured_mcp_servers,
        &selected.tools,
        directory.as_deref(),
        application.event_sender.clone(),
    )
    .await?;
    application.mcp_state = McpState::Ready { servers };
    chats::send_message(application, prompt)?;
    let result = events::run_single_prompt_loop(application, background_events).await;
    if let Some(request) = application.active_request.take() {
        request.abort();
    }
    let response = result?;
    let mut output = io::stdout().lock();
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

async fn run_interactive<BackendType, EventSource>(
    application: &mut Application,
    background_events: &mut Events,
    create_terminal_resources: impl FnOnce() -> (BackendType, EventSource, TerminalMode),
) -> Result<(), ApplicationError>
where
    BackendType: Backend,
    BackendType::Error: Send + Sync + 'static,
    EventSource: Stream<Item = io::Result<Event>> + Unpin,
{
    let (backend, events, terminal_mode) = create_terminal_resources();
    let mut interface = build_interface(
        backend,
        events,
        terminal_mode,
        application.clipboard_command.clone(),
    )?;
    if application.resumed_session && !matches!(application.mode, Mode::OpenaiLogin) {
        interface::scroll_to_bottom(&mut interface);
    }
    let result = async {
        if matches!(application.mode, Mode::OpenaiLogin) {
            let (sender, input) = mpsc::unbounded_channel();
            application.pending_authorization = Some(sender);
            let state_directory = application.state_directory.clone();
            let clipboard_command = application.clipboard_command.clone();
            let event_sender = application.event_sender.clone();
            let connection = application
                .providers
                .provider(&application.session.selection)
                .connection
                .clone();
            let authentication_address = application
                .providers
                .provider(&application.session.selection)
                .get_openai_authentication_address()
                .expect("OpenAI login selects the OpenAI provider")
                .to_owned();
            application.active_request = Some(tokio::spawn(async move {
                let result = providers::perform_openai_login(
                    &state_directory,
                    input,
                    &event_sender,
                    &connection,
                    &authentication_address,
                    clipboard_command.as_deref(),
                )
                .await;
                let event = match result {
                    Ok(()) => events::Event::LoginSucceeded,
                    Err(error) => events::Event::LoginFailed(error.to_string()),
                };
                let _ = event_sender.send(event);
            }));
        }
        events::run_interactive_loop(application, &mut interface, background_events).await
    }
    .await;
    if let Some(request) = application.active_request.take() {
        request.abort();
    }
    let restoration = interface::restore_terminal(&mut interface);
    result.and(restoration)
}

pub(crate) async fn handle_action<BackendType: Backend, EventSource>(
    application: &mut Application,
    interface: &mut Interface<BackendType, EventSource>,
    action: Option<ApplicationAction>,
) -> Result<bool, ApplicationError>
where
    BackendType::Error: Send + Sync + 'static,
{
    match action {
        Some(ApplicationAction::Exit) => return Ok(true),
        Some(ApplicationAction::EditInput) => interface::edit_input(interface).await?,
        Some(ApplicationAction::PrepareHandoff) => {
            match crate::settings::read_handoff(&application.state_directory) {
                Ok(request) => {
                    let request = request.trim_end();
                    if !request.is_empty() {
                        interface::prepend_text(interface, request);
                    }
                }
                Err(error) => interface::show_error(
                    interface,
                    format!("Failed to read handoff request: {error}"),
                ),
            }
        }
        Some(ApplicationAction::Abort) => {
            chats::abort_response(application)?;
            interface::restore_queued_input(interface);
        }
        Some(ApplicationAction::Submit) => {
            if application.pending_authorization.is_some() {
                if let Some(input) = interface::take_input(interface)
                    && let Some(sender) = &application.pending_authorization
                {
                    let _ = sender.send(input);
                }
            } else if !matches!(application.mode, Mode::OpenaiLogin)
                && application.get_mcp_servers().is_some()
            {
                if application.response_started.is_some() {
                    interface::queue_input(interface);
                    interface::scroll_to_bottom(interface);
                } else if let Some(input) = interface::take_input(interface) {
                    chats::send_message(application, input)?;
                    interface::scroll_to_bottom(interface);
                }
            }
        }
        Some(
            action @ (ApplicationAction::StartSession | ApplicationAction::SelectPrompt { .. }),
        ) if !matches!(application.mode, Mode::OpenaiLogin)
            && application.response_started.is_none() =>
        {
            handle_session_selection(application, interface, action).await?;
        }
        Some(ApplicationAction::SwitchModel) if !matches!(application.mode, Mode::OpenaiLogin) => {
            application.session.selection = application
                .providers
                .next_model(&application.session.selection);
            application
                .providers
                .refresh_context_budget(&application.session.selection, &application.event_sender);
        }
        Some(ApplicationAction::SelectModel { provider, model })
            if !matches!(application.mode, Mode::OpenaiLogin) =>
        {
            application.session.selection = providers::ModelSelection { provider, model };
            application
                .providers
                .refresh_context_budget(&application.session.selection, &application.event_sender);
        }
        _ => {}
    }
    Ok(false)
}

async fn handle_session_selection<BackendType: Backend, EventSource>(
    application: &mut Application,
    interface: &mut Interface<BackendType, EventSource>,
    action: ApplicationAction,
) -> Result<(), ApplicationError>
where
    BackendType::Error: Send + Sync + 'static,
{
    let prompt_name = match &action {
        ApplicationAction::SelectPrompt { name } => Some(name.as_str()),
        _ => None,
    };
    let retry = matches!(application.mcp_state, McpState::Failed)
        && prompt_name.is_none_or(|name| name == application.session.get_prompt().name);
    if retry {
        connect_mcp_servers(application);
        return Ok(());
    }
    if let Some(start) = application.session.start_session(prompt_name).await? {
        if application.record {
            application
                .providers
                .set_recording_directory(application.session.get_recording_directory());
        }
        let last_response = match start {
            SessionStart::CurrentPrompt { last_response } => {
                if application.record
                    && let Some(servers) = application.get_mcp_servers()
                {
                    servers.set_recording_directory(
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
        interface::reset_view(interface, true);
        if let Some(response) = last_response {
            interface::prepend_text(interface, &response);
        }
    }
    Ok(())
}

pub(crate) fn apply_event(
    application: &mut Application,
    event: events::Event,
) -> Result<(), ApplicationError> {
    match event {
        events::Event::ContextBudgetReceived { generation, budget } => {
            application
                .providers
                .update_context_budget(generation, budget);
        }
        events::Event::McpConnected { attempt, result } => {
            if let McpState::Connecting {
                attempt: current,
                recording_directory,
                ..
            } = &application.mcp_state
                && *current == attempt
            {
                let directory = recording_directory.clone();
                match result {
                    Ok(servers) => {
                        if application.record
                            && directory.as_ref()
                                != Some(&application.session.get_recording_directory())
                        {
                            servers.set_recording_directory(
                                &application.session.get_recording_directory(),
                                &application.event_sender,
                            )?;
                        }
                        application.mcp_state = McpState::Ready { servers };
                    }
                    Err(error @ ApplicationError::Recording(_)) => return Err(error),
                    Err(error) => {
                        application
                            .session
                            .record_application_error(error.to_string())?;
                        application.mcp_state = McpState::Failed;
                    }
                }
            }
        }
        events::Event::McpRecordingFailed(message) => {
            return Err(ApplicationError::Recording(message));
        }
        events::Event::LoginMessage(message) => {
            application
                .session
                .messages
                .push(crate::sessions::Message::FailedResponse(message));
        }
        events::Event::LoginSucceeded => finish_login(application),
        events::Event::LoginFailed(error) => fail_login(application, error),
        event => chats::apply_event(application, event)?,
    }
    if application.response_started.is_none() {
        application.turn_provider_and_model = None;
    }
    Ok(())
}

fn finish_login(application: &mut Application) {
    application.active_request = None;
    application.pending_authorization = None;
    application.session.clear_messages();
    application.mode = Mode::Interactive;
}

fn fail_login(application: &mut Application, error: String) {
    application.active_request = None;
    application.pending_authorization = None;
    application
        .session
        .messages
        .push(crate::sessions::Message::ApplicationError(error));
}
