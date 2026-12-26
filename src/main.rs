use std::io;

use crossterm::event::EventStream;
use ratatui::backend::CrosstermBackend;
use shdn::{application::run, interface::TerminalMode};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    run(
        std::env::args().skip(1),
        || {
            (
                CrosstermBackend::new(io::stdout()),
                EventStream::new(),
                TerminalMode::Managed,
            )
        },
        io::stdout(),
    )
    .await?;
    Ok(())
}
