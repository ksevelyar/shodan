use std::io;

use crossterm::event::EventStream;
use ratatui::backend::CrosstermBackend;
use shdn::{
    application::run,
    interface::TerminalMode,
    settings::{CommandLine, build_settings_from_arguments, parse_command_line},
};

const HELP: &str = "shdn is a console agent.

Usage: shdn [OPTIONS]
       shdn login openai [OPTIONS]

Options:
  -h, --help                  Show help
  -v, --version               Show version
      --state <PATH>          Select the state directory (default: ~/.shodan)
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
the session, ask the model to summarize it, and start a new session.

Hotkeys:
  Enter                       Send or queue the input
  Shift+Enter                 Insert a newline
  Escape                      Abort the response
  Ctrl+C                      Exit
  Tab                         Start a new session with the current prompt
  Ctrl+<letter>               Select an assigned system prompt
  Ctrl+S                      Prepend the handoff request
  Ctrl+R                      Toggle rendered and raw model responses
  Ctrl+E                      Edit the input with $EDITOR
  Ctrl+L                      Clear the input
  Ctrl+Space                  Cycle through configured models
  Ctrl+0–Ctrl+9               Select a model by slot
  Page Up / Page Down         Scroll the conversation
  Ctrl+End                    Scroll to the bottom
  Left / Right                Move the input cursor
  Up / Down                   Move the cursor or navigate message history
  Backspace                   Delete the previous character";

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let arguments = match parse_command_line(std::env::args().skip(1))? {
        CommandLine::Help => {
            println!("{HELP}");
            return Ok(());
        }
        CommandLine::Version => {
            println!("shdn {}", env!("CARGO_PKG_VERSION"));
            return Ok(());
        }
        CommandLine::Run(arguments) => arguments,
    };
    let home = std::env::var_os("HOME")
        .map(std::path::PathBuf::from)
        .ok_or_else(|| io::Error::other("home directory is unavailable"))?;
    let settings = build_settings_from_arguments(home.join(".shodan"), arguments)?;
    run(settings, || {
        (
            CrosstermBackend::new(io::stdout()),
            EventStream::new(),
            TerminalMode::Managed,
        )
    })
    .await?;
    Ok(())
}
