use std::{error::Error, fmt, io, io::Write, time::Duration};

use futures_util::Stream;
use ratatui::backend::Backend;
use tokio::{sync::mpsc, time::Instant};

use crate::{
    chats,
    interface::{self, build_interface},
    providers,
    sessions::{Message, Session, SessionStart},
    settings::{self, ApplicationAction, ApplicationSettings, CommandLine, Mode},
    tools::{ToolCall, ToolOutput},
};

pub use crate::interface::{Interface, TerminalMode};

const HELP: &str = "
Usage: shdn [OPTIONS]
       shdn login openai [OPTIONS]

Options:
  -h, --help                  Show help
  -v, --version               Show version
      --state <PATH>          Select the state directory (default: ~/.shodan)
      --working-directory <PATH>  Select the working directory
      --provider <PROVIDER>   Select a configured provider
      --model <MODEL>         Select a configured model
      --prompt <PROMPT>       Submit a single prompt
      --system-prompt <NAME>  Select a system prompt
      --tools <NAMES>         Override built-in tools with comma-separated names
      --mcp <NAMES>           Override MCP servers with comma-separated names
      --session <NUMBER>      Resume a saved session, starting with 0 for the latest
      --record                Record provider and MCP interactions

Pass an empty value to --tools or --mcp to select none.
--session cannot be combined with --system-prompt, --tools, or --mcp:
changing these selections would cause a cache miss. To change them, resume
the session, ask the model to summarize it, and start a new session.";

pub enum ApplicationEvent {
    ModelContextResolved {
        generation: u64,
        budget: u64,
    },
    McpConnectionFinished {
        attempt: uuid::Uuid,
        result: Result<crate::mcp::Servers, ApplicationError>,
    },
    McpRecordingFailed(String),
    ProviderLoginMessage(String),
    ProviderLoginSucceeded,
    ProviderLoginFailed(String),
    ModelTextDelta {
        turn: u64,
        content: String,
    },
    ModelThinkingDelta {
        turn: u64,
        content: String,
    },
    ModelToolRequest {
        turn: u64,
        call: ToolCall,
    },
    ModelItemsReceived {
        turn: u64,
        items: Vec<serde_json::Value>,
    },
    ModelResponseCompleted {
        turn: u64,
        prompt_tokens: u64,
        completion_tokens: u64,
        cached_tokens: u64,
        usage_available: bool,
        cost: Option<f64>,
    },
    ToolResult {
        turn: u64,
        call_id: String,
        result: Result<ToolOutput, String>,
    },
    ModelRequestFailed {
        turn: u64,
        error: crate::providers::ProviderError,
    },
    ModelRetryScheduled {
        turn: u64,
        explanation: String,
        delay: Duration,
        retry_number: usize,
        retry_limit: usize,
        cost: Option<f64>,
    },
    ModelRetriesExhausted {
        turn: u64,
        explanation: String,
        retries: usize,
        cost: Option<f64>,
    },
    McpToolRecordingFailed {
        turn: u64,
        error: ApplicationError,
    },
}

pub type ApplicationEvents = mpsc::UnboundedReceiver<ApplicationEvent>;
pub(crate) type ApplicationEventSender = mpsc::UnboundedSender<ApplicationEvent>;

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
    pub(crate) event_sender: ApplicationEventSender,
    pub(crate) active_request: Option<tokio::task::JoinHandle<()>>,
    pub(crate) response_started: Option<Instant>,
    pub(crate) retry_delays: Vec<std::time::Duration>,
    pub(crate) pending_tool_calls: std::collections::VecDeque<crate::tools::ToolCall>,
    state_directory: std::path::PathBuf,
    working_directory: std::path::PathBuf,
    pub(crate) mode: Mode,
    pub(crate) pending_authorization: Option<mpsc::UnboundedSender<String>>,
    pub(crate) clipboard_command: Option<Vec<String>>,
    editor: Option<String>,
    mcp: crate::mcp::Mcp,
    pub(crate) tools: crate::tools::Tools,
    record: bool,
    resumed_session: bool,
}

impl Application {
    pub(crate) fn get_mcp_servers(&self) -> Option<&crate::mcp::Servers> {
        self.mcp.get_servers()
    }

    pub(crate) fn get_mcp_status(&self) -> interface::McpStatus {
        match self.mcp.get_status() {
            crate::mcp::Status::Ready => interface::McpStatus::Ready,
            crate::mcp::Status::Connecting(started) => interface::McpStatus::Connecting(started),
            crate::mcp::Status::Failed => interface::McpStatus::Failed,
        }
    }
}

impl Drop for Application {
    fn drop(&mut self) {
        if let Some(request) = &self.active_request {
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
    let mut session = Session::build(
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
        working_directory: settings.working_directory.clone(),
        clipboard_command: settings.clipboard_command,
        editor: settings.editor,
        mcp: crate::mcp::Mcp::new(settings.mcp_servers, settings.working_directory.clone()),
        tools: crate::tools::Tools::new(settings.webpage_proxy, settings.working_directory),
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

#[doc = "# Errors\nReturns an error if the application cannot run."]
pub async fn run<BackendType, EventSource>(
    arguments: impl IntoIterator<Item = String>,
    create_terminal_resources: impl FnOnce() -> (BackendType, EventSource, TerminalMode),
    mut output: impl Write,
) -> Result<(), ApplicationError>
where
    BackendType: Backend,
    BackendType::Error: Send + Sync + 'static,
    EventSource: Stream<Item = io::Result<crossterm::event::Event>> + Unpin,
{
    let arguments = match settings::parse_command_line(arguments)? {
        CommandLine::Help => {
            writeln!(
                output,
                "{HELP}\n\n{}",
                interface::format_command_line_hotkeys()
            )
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
    let (mut application, mut background_events) = build(settings).await?;
    if !matches!(application.mode, Mode::OpenaiLogin) {
        connect_mcp_servers(&mut application);
    }
    match &application.mode {
        Mode::SinglePrompt(prompt) => {
            let prompt = prompt.clone();
            run_single_prompt(
                &mut application,
                &mut background_events,
                prompt,
                &mut output,
            )
            .await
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
    background_events: &mut ApplicationEvents,
    prompt: String,
    output: &mut impl Write,
) -> Result<(), ApplicationError> {
    while matches!(
        application.mcp.get_status(),
        crate::mcp::Status::Connecting(_)
    ) {
        let event = background_events
            .recv()
            .await
            .expect("the application holds an event sender");
        apply_event(application, event)?;
    }
    chats::send_message(application, prompt)?;
    let result = run_single_prompt_loop(application, background_events).await;
    if let Some(request) = application.active_request.take() {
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

async fn run_interactive<BackendType, EventSource>(
    application: &mut Application,
    background_events: &mut ApplicationEvents,
    create_terminal_resources: impl FnOnce() -> (BackendType, EventSource, TerminalMode),
) -> Result<(), ApplicationError>
where
    BackendType: Backend,
    BackendType::Error: Send + Sync + 'static,
    EventSource: Stream<Item = io::Result<crossterm::event::Event>> + Unpin,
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
                    Ok(()) => ApplicationEvent::ProviderLoginSucceeded,
                    Err(error) => ApplicationEvent::ProviderLoginFailed(error.to_string()),
                };
                let _ = event_sender.send(event);
            }));
        }
        run_interactive_loop(application, &mut interface, background_events).await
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
        Some(ApplicationAction::EditInput) => {
            interface::edit_input(
                interface,
                &application.working_directory,
                application.editor.as_deref(),
            )
            .await?;
        }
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
    let retry = matches!(application.mcp.get_status(), crate::mcp::Status::Failed)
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
        interface::reset_view(interface, true);
        if let Some(response) = last_response {
            interface::prepend_text(interface, &response);
        }
    }
    Ok(())
}

pub(crate) fn apply_event(
    application: &mut Application,
    event: ApplicationEvent,
) -> Result<(), ApplicationError> {
    match event {
        ApplicationEvent::ModelContextResolved { generation, budget } => {
            application
                .providers
                .update_context_budget(generation, budget);
        }
        ApplicationEvent::McpConnectionFinished { attempt, result } => {
            let directory = application
                .record
                .then(|| application.session.get_recording_directory());
            if let Some(error) = application.mcp.finish_connection(
                attempt,
                result,
                directory.as_deref(),
                &application.event_sender,
            )? {
                if matches!(application.mode, Mode::SinglePrompt(_)) {
                    return Err(error);
                }
                application
                    .session
                    .record_application_error(error.to_string())?;
            }
        }
        ApplicationEvent::McpRecordingFailed(message) => {
            return Err(ApplicationError::Recording(message));
        }
        ApplicationEvent::ProviderLoginMessage(message) => {
            application
                .session
                .messages
                .push(crate::sessions::Message::FailedResponse(message));
        }
        ApplicationEvent::ProviderLoginSucceeded => finish_login(application),
        ApplicationEvent::ProviderLoginFailed(error) => fail_login(application, error),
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

async fn run_single_prompt_loop(
    application: &mut Application,
    background_events: &mut ApplicationEvents,
) -> Result<String, ApplicationError> {
    while application.response_started.is_some() {
        let request = application
            .active_request
            .as_mut()
            .expect("an active response has an active request");
        let request_identifier = request.id();
        if let Err(error) = request.await {
            if error.is_panic() {
                std::panic::resume_unwind(error.into_panic());
            }
            panic!("active request was cancelled unexpectedly: {error}");
        }
        while let Ok(event) = background_events.try_recv() {
            apply_event(application, event)?;
            if application
                .active_request
                .as_ref()
                .is_none_or(|request| request.id() != request_identifier)
            {
                break;
            }
        }
        if application.response_started.is_some()
            && application
                .active_request
                .as_ref()
                .is_none_or(|request| request.id() == request_identifier)
        {
            panic!("request ended without completing its work");
        }
    }
    match application.session.messages.last() {
        Some(Message::ModelResponse { content, .. }) => Ok(content.clone()),
        _ => panic!("completed conversation has a final model response"),
    }
}

async fn run_interactive_loop<BackendType, EventSource>(
    application: &mut Application,
    interface: &mut Interface<BackendType, EventSource>,
    events: &mut ApplicationEvents,
) -> Result<(), ApplicationError>
where
    BackendType: Backend,
    BackendType::Error: Send + Sync + 'static,
    EventSource: Stream<Item = io::Result<crossterm::event::Event>> + Unpin,
{
    loop {
        interface::draw(
            interface,
            &application.session,
            &application.providers,
            application
                .get_mcp_servers()
                .map_or(0, crate::mcp::Servers::count_tools),
            application.response_started,
            application.get_mcp_status(),
            &application.hotkeys,
        )?;
        tokio::select! {
            input = interface::wait_for_input(interface) => {
                let action = interface::handle_input(interface, input?, &application.session.messages, &application.hotkeys, matches!(application.mode, Mode::Interactive));
                if handle_action(application, interface, action).await? {
                    return Ok(());
                }
            }
            event = events.recv() => {
                let event = event.expect("the application holds an event sender");
                let login_succeeded = matches!(event, ApplicationEvent::ProviderLoginSucceeded);
                let response_failed = matches!(event, ApplicationEvent::ModelRequestFailed { .. } | ApplicationEvent::ModelRetriesExhausted { .. } | ApplicationEvent::McpToolRecordingFailed { .. });
                let response_was_active = application.response_started.is_some();
                apply_event(application, event)?;
                if response_was_active && application.response_started.is_none() {
                    if response_failed || application.get_mcp_servers().is_none() {
                        interface::restore_queued_input(interface);
                    } else if let Some(message) = interface::take_queued_input(interface) {
                        chats::send_message(application, message)?;
                        interface::scroll_to_bottom(interface);
                    }
                }
                if login_succeeded {
                    interface::finish_login(interface);
                    connect_mcp_servers(application);
                }
            }
            () = tokio::time::sleep(Duration::from_millis(80)), if application.response_started.is_some() || matches!(application.get_mcp_status(), interface::McpStatus::Connecting(_)) || interface::is_selection_dragging(interface) => {
                interface::advance_selection_scroll(interface);
            }
        }
    }
}
