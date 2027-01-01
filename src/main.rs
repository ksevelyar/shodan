use std::io::{self, Write};

use crossterm::event::EventStream;
use ratatui::backend::CrosstermBackend;
use shdn::applications::{self, CommandLine, configuration::Mode, tui::TerminalMode};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let arguments = match applications::parse_command_line(std::env::args().skip(1))? {
        CommandLine::Help => {
            writeln!(io::stdout(), "{}", applications::format_help())?;
            return Ok(());
        }
        CommandLine::Version => {
            writeln!(io::stdout(), "shdn {}", env!("CARGO_PKG_VERSION"))?;
            return Ok(());
        }
        CommandLine::Run(arguments) => *arguments,
    };
    let settings = applications::configuration::load_application_settings(arguments)?;
    match settings.mode.clone() {
        Mode::SinglePrompt { prompt, benchmark } => {
            applications::cli::run(settings, prompt, benchmark, io::stdout()).await?;
        }
        Mode::Tui => {
            applications::tui::run(settings, || {
                (
                    CrosstermBackend::new(io::stdout()),
                    EventStream::new(),
                    TerminalMode::Managed,
                )
            })
            .await?;
        }
    }
    Ok(())
}
