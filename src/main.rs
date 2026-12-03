use std::io;

use crossterm::event::EventStream;
use ratatui::backend::CrosstermBackend;
use shodan::{
    application::run,
    interface::TerminalMode,
    settings::{CommandLine, build_settings_from_arguments, parse_command_line},
};

const HELP: &str = "Shodan is a console agent.

Usage: shodan [OPTIONS]
       shodan login openai [OPTIONS]

Options:
  -h, --help                  Show help
  -v, --version               Show version
      --provider <PROVIDER>   Select a configured provider
      --model <MODEL>         Select a configured model
      --prompt <PROMPT>       Submit a single prompt
      --system-prompt <NAME>  Select a system prompt
      --session <NUMBER>      Resume a saved session
      --record                Record provider and MCP interactions";

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let arguments = match parse_command_line(std::env::args().skip(1))? {
        CommandLine::Help => {
            println!("{HELP}");
            return Ok(());
        }
        CommandLine::Version => {
            println!("shodan {}", env!("CARGO_PKG_VERSION"));
            return Ok(());
        }
        CommandLine::Run(arguments) => arguments,
    };
    let home = std::env::var_os("HOME")
        .map(std::path::PathBuf::from)
        .ok_or_else(|| io::Error::other("home directory is unavailable"))?;
    let settings = build_settings_from_arguments(home, arguments)?;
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
