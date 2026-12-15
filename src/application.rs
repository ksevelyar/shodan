use std::{error::Error, fmt, io, io::Write, time::Duration};

use futures_util::Stream;
use ratatui::backend::Backend;
use tokio::{sync::mpsc, time::Instant};

use crate::{
    interface::{self, build_interface},
    providers,
    sessions::{Message, Session, SessionStart},
    settings::{self, ApplicationSettings, CommandLine, Mode},
    tools::{self, ToolCall, ToolOutput},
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
    UxMessageSubmitted(String),
    UxResponseAbortRequested,
    UxExitRequested,
    UxInputEditRequested,
    UxHandoffRequested,
    UxLoginCancelRequested,
    UxLoginInputSubmitted(String),
    UxSessionStartRequested,
    UxModelSwitchRequested,
    UxModelSelected {
        provider: String,
        model: String,
    },
    UxPromptSelected {
        name: String,
    },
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

struct ActiveTurn {
    id: u64,
    provider: providers::Provider,
    model: crate::settings::Model,
    request: Option<tokio::task::JoinHandle<()>>,
    started: Instant,
    pending_tools: std::collections::VecDeque<ToolCall>,
}

pub struct Application {
    pub(crate) session: Session,
    next_turn_id: u64,
    pub(crate) hotkeys: crate::settings::Hotkeys,
    pub(crate) providers: providers::Providers,
    active_turn: Option<ActiveTurn>,
    pub(crate) event_sender: ApplicationEventSender,
    pub(crate) retry_delays: Vec<std::time::Duration>,
    state_directory: std::path::PathBuf,
    working_directory: std::path::PathBuf,
    pub(crate) mode: Mode,
    login: Option<providers::Login>,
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
        if let Some(request) = self
            .active_turn
            .as_ref()
            .and_then(|turn| turn.request.as_ref())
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
    let (event_sender, application_events) = mpsc::unbounded_channel();
    let mut application = Application {
        session,
        next_turn_id: 0,
        hotkeys: settings.hotkeys,
        providers,
        active_turn: None,
        event_sender,
        retry_delays: settings.retry_delays,
        state_directory: settings.state_directory,
        working_directory: settings.working_directory.clone(),
        clipboard_command: settings.clipboard_command,
        editor: settings.editor,
        mcp: crate::mcp::Mcp::new(settings.mcp_servers, settings.working_directory.clone()),
        tools: crate::tools::Tools::new(settings.webpage_proxy, settings.working_directory),
        record,
        resumed_session,
        mode: settings.mode,
        login: None,
    };
    application
        .providers
        .refresh_context_budget(&application.session.selection, &application.event_sender);
    Ok((application, application_events))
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
    let login = settings.login;
    let (mut application, mut application_events) = build(settings).await?;
    if !login {
        connect_mcp_servers(&mut application);
    }
    match &application.mode {
        Mode::Cli(prompt) => {
            let prompt = prompt.clone();
            run_single_prompt::<BackendType, EventSource>(
                &mut application,
                &mut application_events,
                prompt,
                &mut output,
            )
            .await
        }
        Mode::Tui => {
            run_interactive(
                &mut application,
                &mut application_events,
                create_terminal_resources,
                login,
            )
            .await
        }
    }
}

async fn run_single_prompt<BackendType, EventSource>(
    application: &mut Application,
    application_events: &mut ApplicationEvents,
    prompt: String,
    output: &mut impl Write,
) -> Result<(), ApplicationError>
where
    BackendType: Backend,
    BackendType::Error: Send + Sync + 'static,
{
    while matches!(
        application.mcp.get_status(),
        crate::mcp::Status::Connecting(_)
    ) {
        let event = application_events
            .recv()
            .await
            .expect("the application holds an event sender");
        apply_event::<BackendType, EventSource>(application, None, event).await?;
    }
    application
        .event_sender
        .send(ApplicationEvent::UxMessageSubmitted(prompt))
        .expect("the application event receiver is available");
    while application.active_turn.is_none() {
        let event = application_events
            .recv()
            .await
            .expect("the application holds an event sender");
        apply_event::<BackendType, EventSource>(application, None, event).await?;
    }
    let result =
        run_single_prompt_loop::<BackendType, EventSource>(application, application_events).await;
    if let Some(request) = application
        .active_turn
        .as_mut()
        .and_then(|turn| turn.request.take())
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

async fn run_interactive<BackendType, EventSource>(
    application: &mut Application,
    application_events: &mut ApplicationEvents,
    create_terminal_resources: impl FnOnce() -> (BackendType, EventSource, TerminalMode),
    login: bool,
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
    if application.resumed_session {
        interface::scroll_to_bottom(&mut interface);
    }
    let result = async {
        if login {
            interface::start_login(&mut interface);
            application.login = Some(providers::start_openai_login(
                application
                    .providers
                    .provider(&application.session.selection),
                &application.state_directory,
                &application.event_sender,
                application.clipboard_command.as_deref(),
            ));
        }
        run_interactive_loop(application, &mut interface, application_events).await
    }
    .await;
    if let Some(request) = application
        .active_turn
        .as_mut()
        .and_then(|turn| turn.request.take())
    {
        request.abort();
    }
    application.login = None;
    let restoration = interface::restore_terminal(&mut interface);
    result.and(restoration)
}

async fn start_session<BackendType: Backend, EventSource>(
    application: &mut Application,
    interface: &mut Interface<BackendType, EventSource>,
    prompt_name: Option<&str>,
) -> Result<(), ApplicationError>
where
    BackendType::Error: Send + Sync + 'static,
{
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

fn prepare_handoff<BackendType: Backend, EventSource>(
    application: &Application,
    interface: &mut Interface<BackendType, EventSource>,
) {
    match settings::read_handoff(&application.state_directory) {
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

fn complete_turn<BackendType: Backend, EventSource>(
    application: &mut Application,
    interface: Option<&mut Interface<BackendType, EventSource>>,
) {
    application.active_turn = None;
    if let Some(interface) = interface {
        interface::finish_turn(
            interface,
            application.get_mcp_servers().is_some(),
            &application.event_sender,
        );
    }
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
    let messages = application.session.prepare_user_request(content)?;
    let id = application.next_turn_id;
    application.next_turn_id = application.next_turn_id.wrapping_add(1);
    application.active_turn = Some(ActiveTurn {
        id,
        provider: application
            .providers
            .provider(&application.session.selection)
            .clone(),
        model: application
            .providers
            .model(&application.session.selection)
            .clone(),
        request: None,
        started: Instant::now(),
        pending_tools: std::collections::VecDeque::new(),
    });
    start_response(application, messages);
    Ok(())
}

fn start_response(application: &mut Application, messages: Vec<Message>) {
    let turn = application
        .active_turn
        .as_ref()
        .expect("a response has an active turn");
    let provider = turn.provider.clone();
    let selected_model = &turn.model;
    let session_identifier = application.session.get_identifier().to_owned();
    let mut available_tools = tools::describe_tools(&application.session.get_prompt().tools);
    available_tools.extend(
        application
            .get_mcp_servers()
            .expect("an active response has connected MCP servers")
            .describe_tools(),
    );
    let model = selected_model.name.clone();
    let thinking_level = selected_model.thinking_level;
    let event_sender = application.event_sender.clone();
    let turn = turn.id;
    let retry_delays = application.retry_delays.clone();
    let request = tokio::spawn(async move {
        let request = providers::ResponseRequest {
            model: &model,
            thinking_level,
            messages: &messages,
            tools: &available_tools,
            session_identifier: &session_identifier,
            turn,
        };
        providers::stream_response(&provider, &request, &event_sender, &retry_delays).await;
    });
    application
        .active_turn
        .as_mut()
        .expect("a response has an active turn")
        .request = Some(request);
}

fn abort_response<BackendType: Backend, EventSource>(
    application: &mut Application,
    interface: Option<&mut Interface<BackendType, EventSource>>,
) -> Result<(), ApplicationError> {
    let Some(turn) = application.active_turn.take() else {
        return Ok(());
    };
    if let Some(request) = turn.request {
        request.abort();
    }
    application.session.mark_response_aborted()?;
    if let Some(interface) = interface {
        interface::restore_queued_input(interface);
    }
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
    let turn = application
        .active_turn
        .as_ref()
        .expect("a tool has an active turn")
        .id;
    let event_sender = application.event_sender.clone();
    let allowed = application.session.get_prompt().tools.contains(&call.name);
    let selected_tool = application
        .get_mcp_servers()
        .expect("an active response has connected MCP servers")
        .select_tool(&call.name);
    let tools = application.tools.clone();
    let request = tokio::spawn(async move {
        let result = if let Some(tool) = selected_tool {
            match tool.call(&call.arguments).await {
                Ok(result) => result,
                Err(error) => {
                    let _ =
                        event_sender.send(ApplicationEvent::McpToolRecordingFailed { turn, error });
                    return;
                }
            }
        } else if allowed {
            tools.execute(&call.name, &call.arguments).await
        } else {
            Err("Error: tool unavailable for selected system prompt".to_owned())
        };
        let _ = event_sender.send(ApplicationEvent::ToolResult {
            turn,
            call_id: call.id,
            result,
        });
    });
    application
        .active_turn
        .as_mut()
        .expect("a tool has an active turn")
        .request = Some(request);
}

fn fail_turn<BackendType: Backend, EventSource>(
    application: &mut Application,
    interface: Option<&mut Interface<BackendType, EventSource>>,
    error: ApplicationError,
    cost: Option<f64>,
) -> Result<(), ApplicationError> {
    application.active_turn = None;
    if matches!(error, ApplicationError::Recording(_)) || matches!(application.mode, Mode::Cli(_)) {
        application.session.fail_response(None, cost)?;
        return Err(error);
    }
    application
        .session
        .fail_response(Some(format!("Request failed: {error}")), cost)?;
    if let Some(interface) = interface {
        interface::restore_queued_input(interface);
    }
    Ok(())
}

fn fail_model_request<BackendType: Backend, EventSource>(
    application: &mut Application,
    interface: Option<&mut Interface<BackendType, EventSource>>,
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
    fail_turn(application, interface, error, cost)
}

fn finish_model_retries<BackendType: Backend, EventSource>(
    application: &mut Application,
    interface: Option<&mut Interface<BackendType, EventSource>>,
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
    if let Some(interface) = interface {
        interface::restore_queued_input(interface);
    }
    Ok(())
}

fn complete_model_response<BackendType: Backend, EventSource>(
    application: &mut Application,
    interface: Option<&mut Interface<BackendType, EventSource>>,
    prompt_tokens: u64,
    completion_tokens: u64,
    cached_tokens: u64,
    usage_available: bool,
    cost: Option<f64>,
) -> Result<(), ApplicationError> {
    let active_turn = application
        .active_turn
        .as_mut()
        .expect("the response belongs to an active turn");
    active_turn.request = None;
    let response_time = Some(active_turn.started.elapsed());
    let Some(calls) = application.session.complete_response(
        prompt_tokens,
        completion_tokens,
        cached_tokens,
        usage_available,
        response_time,
        cost,
    )?
    else {
        return Ok(());
    };
    if calls.is_empty() {
        complete_turn(application, interface);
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
    turn.request = None;
    application.session.record_tool_result(call_id, result)?;
    if !turn.pending_tools.is_empty() {
        start_next_tool(application);
        return Ok(());
    }
    let messages = application.session.prepare_model_request();
    start_response(application, messages);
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
    application
        .session
        .record_application_error(error.to_string())
}

fn select_model(application: &mut Application, selection: providers::ModelSelection) {
    application.session.selection = selection;
    application
        .providers
        .refresh_context_budget(&application.session.selection, &application.event_sender);
}

fn switch_model(application: &mut Application) {
    let selection = application
        .providers
        .next_model(&application.session.selection);
    select_model(application, selection);
}

fn submit_login_input(application: &Application, input: String) {
    if let Some(login) = &application.login {
        login.submit_input(input);
    }
}

fn finish_provider_login<BackendType: Backend, EventSource>(
    application: &mut Application,
    interface: &mut Interface<BackendType, EventSource>,
) {
    application.login = None;
    interface::finish_login(interface);
    connect_mcp_servers(application);
}

fn fail_login<BackendType: Backend, EventSource>(
    application: &mut Application,
    interface: &mut Interface<BackendType, EventSource>,
    error: String,
) {
    application.login = None;
    interface::show_login_error(interface, error);
}

async fn apply_event<BackendType, EventSource>(
    application: &mut Application,
    interface: Option<&mut Interface<BackendType, EventSource>>,
    event: ApplicationEvent,
) -> Result<bool, ApplicationError>
where
    BackendType: Backend,
    BackendType::Error: Send + Sync + 'static,
{
    match event {
        ApplicationEvent::UxMessageSubmitted(message) => {
            submit_message(application, message)?;
        }
        ApplicationEvent::UxResponseAbortRequested => {
            abort_response(application, interface)?;
        }
        ApplicationEvent::UxExitRequested => return Ok(true),
        ApplicationEvent::UxInputEditRequested => {
            let interface = interface.expect("editing input requires an interface");
            interface::edit_input(
                interface,
                &application.working_directory,
                application.editor.as_deref(),
            )
            .await?;
        }
        ApplicationEvent::UxHandoffRequested => {
            let interface = interface.expect("preparing a handoff requires an interface");
            prepare_handoff(application, interface);
        }
        ApplicationEvent::UxSessionStartRequested if application.active_turn.is_none() => {
            let interface = interface.expect("selecting a session requires an interface");
            start_session(application, interface, None).await?;
        }
        ApplicationEvent::UxPromptSelected { name } if application.active_turn.is_none() => {
            let interface = interface.expect("selecting a prompt requires an interface");
            start_session(application, interface, Some(&name)).await?;
        }
        ApplicationEvent::UxLoginCancelRequested => {
            let interface = interface.expect("login requires an interface");
            finish_provider_login(application, interface);
        }
        ApplicationEvent::UxLoginInputSubmitted(input) => {
            submit_login_input(application, input);
        }
        ApplicationEvent::UxModelSwitchRequested => {
            switch_model(application);
        }
        ApplicationEvent::UxModelSelected { provider, model } => {
            select_model(application, providers::ModelSelection { provider, model });
        }
        ApplicationEvent::ProviderLoginMessage(message) if application.login.is_some() => {
            let interface = interface.expect("login requires an interface");
            interface::show_login_message(interface, message);
        }
        ApplicationEvent::ProviderLoginSucceeded if application.login.is_some() => {
            let interface = interface.expect("login requires an interface");
            finish_provider_login(application, interface);
        }
        ApplicationEvent::ProviderLoginFailed(error) if application.login.is_some() => {
            let interface = interface.expect("login requires an interface");
            fail_login(application, interface, error);
        }
        ApplicationEvent::ModelContextResolved { generation, budget } => {
            application
                .providers
                .update_context_budget(generation, budget);
        }
        ApplicationEvent::McpConnectionFinished { attempt, result } => {
            finish_mcp_connection(application, attempt, result)?;
        }
        ApplicationEvent::McpRecordingFailed(message) => {
            return Err(ApplicationError::Recording(message));
        }

        ApplicationEvent::ModelTextDelta { turn, content } if is_active_turn(application, turn) => {
            application.session.append_response_text(&content);
        }
        ApplicationEvent::ModelThinkingDelta { turn, content }
            if is_active_turn(application, turn) =>
        {
            application.session.append_response_thinking(&content);
        }
        ApplicationEvent::ModelToolRequest { turn, call } if is_active_turn(application, turn) => {
            application.session.add_tool_request(call);
        }
        ApplicationEvent::ModelItemsReceived { turn, items }
            if is_active_turn(application, turn) =>
        {
            application.session.set_provider_items(items);
        }
        ApplicationEvent::ModelResponseCompleted {
            turn,
            prompt_tokens,
            completion_tokens,
            cached_tokens,
            usage_available,
            cost,
        } if is_active_turn(application, turn) => {
            complete_model_response(
                application,
                interface,
                prompt_tokens,
                completion_tokens,
                cached_tokens,
                usage_available,
                cost,
            )?;
        }
        ApplicationEvent::ToolResult {
            turn,
            call_id,
            result,
        } if is_active_turn(application, turn) => {
            complete_tool_call(application, call_id, result)?;
        }
        ApplicationEvent::ModelRetryScheduled {
            turn,
            explanation,
            delay,
            retry_number,
            retry_limit,
            cost,
        } if is_active_turn(application, turn) => {
            application.session.record_retry(
                &explanation,
                delay,
                retry_number,
                retry_limit,
                cost,
            )?;
        }
        ApplicationEvent::ModelRetriesExhausted {
            turn,
            explanation,
            retries,
            cost,
        } if is_active_turn(application, turn) => {
            finish_model_retries(application, interface, &explanation, retries, cost)?;
        }
        ApplicationEvent::ModelRequestFailed { turn, error }
            if is_active_turn(application, turn) =>
        {
            fail_model_request(application, interface, error)?;
        }
        ApplicationEvent::McpToolRecordingFailed { turn, error }
            if is_active_turn(application, turn) =>
        {
            fail_turn(application, interface, error, None)?;
        }
        _ => {}
    }
    Ok(false)
}

async fn run_single_prompt_loop<BackendType, EventSource>(
    application: &mut Application,
    application_events: &mut ApplicationEvents,
) -> Result<String, ApplicationError>
where
    BackendType: Backend,
    BackendType::Error: Send + Sync + 'static,
{
    while application.active_turn.is_some() {
        let request = application
            .active_turn
            .as_mut()
            .and_then(|turn| turn.request.as_mut())
            .expect("an active response has an active request");
        let request_identifier = request.id();
        if let Err(error) = request.await {
            if error.is_panic() {
                std::panic::resume_unwind(error.into_panic());
            }
            panic!("active request was cancelled unexpectedly: {error}");
        }
        while let Ok(event) = application_events.try_recv() {
            apply_event::<BackendType, EventSource>(application, None, event).await?;
            if application
                .active_turn
                .as_ref()
                .and_then(|turn| turn.request.as_ref())
                .is_none_or(|request| request.id() != request_identifier)
            {
                break;
            }
        }
        if application.active_turn.is_some()
            && application
                .active_turn
                .as_ref()
                .and_then(|turn| turn.request.as_ref())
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
            application.active_turn.as_ref().map(|turn| turn.started),
            application.get_mcp_status(),
            &application.hotkeys,
        )?;
        tokio::select! {
            biased;
            event = events.recv() => {
                let event = event.expect("the application holds an event sender");
                if apply_event(application, Some(interface), event).await? {
                    return Ok(());
                }
            }
            input = interface::wait_for_input(interface) => {
                if let Some(event) = interface::handle_input(interface, input?, &application.session.messages, &application.hotkeys, if application.get_mcp_servers().is_none() {
                    interface::SubmissionStatus::Unavailable
                } else if application.active_turn.is_some() {
                    interface::SubmissionStatus::Responding
                } else {
                    interface::SubmissionStatus::Ready
                }) {
                    application.event_sender.send(event).expect("the application event receiver is available");
                }
            }
            () = tokio::time::sleep(Duration::from_millis(80)), if application.active_turn.is_some() || matches!(application.get_mcp_status(), interface::McpStatus::Connecting(_)) || interface::is_selection_dragging(interface) => {
                interface::advance_selection_scroll(interface);
            }
        }
    }
}
