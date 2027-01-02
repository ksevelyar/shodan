pub mod cli;
pub mod configuration;
pub mod tui;

use std::{fmt::Write as _, io, path::PathBuf};

use crate::{
    agent::ApplicationError,
    applications::configuration::{CONFIGURED_HOTKEY_DESCRIPTION, Hotkeys},
    sessions::Statistics,
};

pub(crate) async fn run_agent(
    agent: crate::agent::AgentRuntime,
    frontend: impl std::future::Future<Output = Result<(), crate::agent::ApplicationError>>,
) -> Result<(), crate::agent::ApplicationError> {
    let mut tasks = tokio::task::JoinSet::new();
    tasks.spawn(agent.run());
    tokio::pin!(frontend);
    tokio::select! {
        result = tasks.join_next() => {
            let frontend_result = frontend.await;
            match result.expect("the application task is running") {
                Ok(result) => result.and(frontend_result),
                Err(error) if error.is_panic() => std::panic::resume_unwind(error.into_panic()),
                Err(error) => Err(ApplicationError::Output(format!("Application task failed: {error}"))),
            }
        },
        result = &mut frontend => result,
    }
}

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
      --benchmark             Print benchmark measurements as JSON
      --system-prompt <NAME>  Select a system prompt
      --tools <NAMES>         Override built-in tools with comma-separated names
      --mcp <NAMES>           Override MCP servers with comma-separated names
      --session <NUMBER>      Resume a saved session, starting with 0 for the latest
      --record                Record provider and MCP interactions

Pass an empty value to --tools or --mcp to select none.
--session cannot be combined with --system-prompt, --tools, or --mcp:
changing these selections would cause a cache miss. To change them, resume
the session, ask the model to summarize it, and start a new session.";

#[must_use]
pub fn format_help() -> String {
    let mut output = format!("{HELP}\n\nHotkeys:\n");
    for (key, command) in Hotkeys::default().get_bindings() {
        writeln!(output, "  {key:<26}  {command}").expect("writing to a string succeeds");
    }
    write!(
        output,
        "  {:<26}  {CONFIGURED_HOTKEY_DESCRIPTION}",
        "Configured hotkey"
    )
    .expect("writing to a string succeeds");
    output
}

pub enum CommandLine {
    Help,
    Version,
    Run(Box<Arguments>),
}

#[derive(serde::Serialize)]
struct BenchmarkReport {
    status: &'static str,
    final_message: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
    duration: f64,
    provider_duration: f64,
    tool_calls: u64,
    input_tokens: Option<u64>,
    output_tokens: Option<u64>,
    cached_tokens: Option<u64>,
    output_tokens_per_second: Option<f64>,
    peak_context_tokens: Option<u64>,
}

pub(crate) fn write_benchmark_report(
    statistics: &Statistics,
    result: Result<&str, &ApplicationError>,
    output: &mut impl io::Write,
) -> Result<(), ApplicationError> {
    let (final_message, error) = match result {
        Ok(response) => (Some(response.to_owned()), None),
        Err(error) => (None, Some(error.to_string())),
    };
    let status = if error.is_some() {
        "failed"
    } else {
        "completed"
    };
    let usage_available = statistics.peak_context_tokens.is_some();
    let output_tokens = usage_available.then_some(statistics.total_output_tokens);
    let provider_duration = statistics.total_response_duration.as_secs_f64();
    let output_tokens_per_second = output_tokens.and_then(|tokens| {
        (provider_duration > 0.0).then(|| {
            let rate = serde_json::Number::from(tokens)
                .as_f64()
                .expect("an output token count converts to f64")
                / provider_duration;
            (rate * 10.0).round() / 10.0
        })
    });
    let report = BenchmarkReport {
        status,
        final_message,
        error,
        duration: statistics.duration.as_secs_f64(),
        provider_duration,
        tool_calls: statistics.tool_calls,
        input_tokens: usage_available.then_some(statistics.total_input_tokens),
        output_tokens,
        cached_tokens: usage_available.then_some(statistics.total_cached_tokens),
        output_tokens_per_second,
        peak_context_tokens: statistics.peak_context_tokens,
    };
    let serialized = serde_json::to_string(&report).map_err(|error| {
        ApplicationError::Output(format!("Failed to serialize benchmark results: {error}"))
    })?;
    writeln!(output, "{serialized}")
        .map_err(|error| ApplicationError::Output(format!("Failed to write response: {error}")))
}

#[derive(Default)]
pub struct Arguments {
    pub(crate) state: Option<PathBuf>,
    pub(crate) working_directory: Option<PathBuf>,
    pub(crate) provider: Option<String>,
    pub(crate) model: Option<String>,
    pub(crate) record: bool,
    pub(crate) benchmark: bool,
    pub(crate) login: bool,
    pub(crate) prompt: Option<String>,
    pub(crate) session_number: Option<usize>,
    pub(crate) system_prompt: Option<String>,
    pub(crate) tools: Option<Vec<String>>,
    pub(crate) mcp: Option<Vec<String>>,
}

fn parse_working_directory(arguments: &mut impl Iterator<Item = String>) -> io::Result<PathBuf> {
    let value = arguments
        .next()
        .filter(|value| !value.is_empty())
        .ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::InvalidInput,
                "--working-directory requires a nonempty path",
            )
        })?;
    Ok(PathBuf::from(value))
}

fn validate_arguments(arguments: &Arguments) -> Result<(), ApplicationError> {
    if arguments.benchmark && arguments.prompt.is_none() {
        return Err(ApplicationError::Arguments(
            "--benchmark requires --prompt".to_owned(),
        ));
    }
    if arguments.benchmark && arguments.session_number.is_some() {
        return Err(ApplicationError::Arguments(
            "--benchmark cannot be combined with --session".to_owned(),
        ));
    }
    let conflict = if arguments.system_prompt.is_some() {
        Some(("--system-prompt", "the system prompt"))
    } else if arguments.tools.is_some() {
        Some(("--tools", "tools"))
    } else if arguments.mcp.is_some() {
        Some(("--mcp", "MCP servers"))
    } else {
        None
    };
    if arguments.session_number.is_some()
        && let Some((option, selection)) = conflict
    {
        return Err(ApplicationError::Arguments(format!(
            "{option} cannot be combined with --session because changing {selection} would cause a cache miss. Resume the session, ask the model to summarize it, and start a new session."
        )));
    }
    if arguments.login && arguments.session_number.is_some() {
        return Err(ApplicationError::Arguments(
            "login cannot be combined with --session".to_owned(),
        ));
    }
    if arguments.login && arguments.prompt.is_some() {
        return Err(ApplicationError::Arguments(
            "login cannot be combined with --prompt".to_owned(),
        ));
    }
    Ok(())
}

#[doc = "# Errors\nReturns an error if arguments are invalid."]
pub fn parse_command_line(
    arguments: impl IntoIterator<Item = String>,
) -> Result<CommandLine, ApplicationError> {
    let command = parse_arguments(arguments)
        .map_err(|error| ApplicationError::Arguments(format!("Invalid arguments: {error}")))?;
    if let CommandLine::Run(arguments) = &command {
        validate_arguments(arguments)?;
    }
    Ok(command)
}

fn parse_arguments(arguments: impl IntoIterator<Item = String>) -> io::Result<CommandLine> {
    let mut parsed = Arguments::default();
    let mut arguments = arguments.into_iter();
    while let Some(argument) = arguments.next() {
        match argument.as_str() {
            "-h" | "--help" => return Ok(CommandLine::Help),
            "-v" | "--version" => return Ok(CommandLine::Version),
            "login" => {
                let provider = arguments.next().ok_or_else(|| {
                    io::Error::new(io::ErrorKind::InvalidInput, "login requires a provider")
                })?;
                if provider != "openai" {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidInput,
                        format!("unknown login provider: {provider}"),
                    ));
                }
                parsed.login = true;
            }
            "--state" => {
                let value = arguments.next().ok_or_else(|| {
                    io::Error::new(io::ErrorKind::InvalidInput, "--state requires a path")
                })?;
                if value.is_empty() {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidInput,
                        "--state requires a nonempty path",
                    ));
                }
                parsed.state = Some(PathBuf::from(value));
            }
            "--working-directory" => {
                parsed.working_directory = Some(parse_working_directory(&mut arguments)?);
            }
            "--provider" => {
                parsed.provider = Some(arguments.next().ok_or_else(|| {
                    io::Error::new(io::ErrorKind::InvalidInput, "--provider requires a value")
                })?);
            }
            "--model" => {
                parsed.model = Some(arguments.next().ok_or_else(|| {
                    io::Error::new(io::ErrorKind::InvalidInput, "--model requires a value")
                })?);
            }
            "--prompt" => {
                parsed.prompt = Some(arguments.next().ok_or_else(|| {
                    io::Error::new(io::ErrorKind::InvalidInput, "--prompt requires a value")
                })?);
            }
            "--system-prompt" => {
                parsed.system_prompt = Some(arguments.next().ok_or_else(|| {
                    io::Error::new(
                        io::ErrorKind::InvalidInput,
                        "--system-prompt requires a value",
                    )
                })?);
            }
            "--tools" | "--mcp" => {
                let value = arguments.next().ok_or_else(|| {
                    io::Error::new(
                        io::ErrorKind::InvalidInput,
                        format!("{argument} requires a value"),
                    )
                })?;
                let names = if value.is_empty() {
                    Vec::new()
                } else {
                    value.split(',').map(str::to_owned).collect()
                };
                if argument == "--tools" {
                    parsed.tools = Some(names);
                } else {
                    parsed.mcp = Some(names);
                }
            }
            "--session" => {
                let value = arguments.next().ok_or_else(|| {
                    io::Error::new(io::ErrorKind::InvalidInput, "--session requires a number")
                })?;
                parsed.session_number = Some(value.parse().map_err(|_| {
                    io::Error::new(
                        io::ErrorKind::InvalidInput,
                        format!("invalid session number: {value}"),
                    )
                })?);
            }
            "--record" => parsed.record = true,
            "--benchmark" => parsed.benchmark = true,
            _ => {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    format!("unknown argument: {argument}"),
                ));
            }
        }
    }
    Ok(CommandLine::Run(Box::new(parsed)))
}
