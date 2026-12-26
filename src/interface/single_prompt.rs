use std::io::Write;

use tokio::sync::mpsc;

use crate::{
    application::{ApplicationError, ApplicationEvent, ApplicationEventSender},
    cli,
    interface::{McpStatus, TurnOutcome, Update, UxEvent},
};

pub(crate) async fn run_single_prompt(
    prompt: String,
    benchmark: bool,
    initial_status: McpStatus,
    events: ApplicationEventSender,
    mut updates: mpsc::UnboundedReceiver<Update>,
    output: &mut impl Write,
) -> Result<(), ApplicationError> {
    let mut prompt = Some(prompt);
    submit_when_ready(&mut prompt, initial_status, &events)?;
    while let Some(update) = updates.recv().await {
        match update {
            Update::Status(status) if prompt.is_some() => {
                submit_when_ready(&mut prompt, status.mcp, &events)?;
            }
            Update::TurnFinished(TurnOutcome::Completed {
                response,
                statistics,
            }) => {
                if benchmark {
                    return cli::write_benchmark_report(&statistics, Ok(&response), output);
                }
                output.write_all(response.as_bytes()).map_err(|error| {
                    ApplicationError::Output(format!("Failed to write response: {error}"))
                })?;
                if !response.ends_with('\n') {
                    writeln!(output).map_err(|error| {
                        ApplicationError::Output(format!("Failed to write response: {error}"))
                    })?;
                }
                return Ok(());
            }
            Update::TurnFinished(TurnOutcome::Failed { error, statistics }) => {
                if benchmark {
                    cli::write_benchmark_report(&statistics, Err(&error), output)?;
                }
                return Err(error);
            }
            Update::TurnFinished(TurnOutcome::Aborted) => {
                return Err(ApplicationError::Provider("Request was aborted".to_owned()));
            }
            Update::Fatal(error) => return Err(error),
            _ => {}
        }
    }
    Err(ApplicationError::Output(
        "Application stopped before the prompt completed".to_owned(),
    ))
}

fn submit_when_ready(
    prompt: &mut Option<String>,
    status: McpStatus,
    events: &ApplicationEventSender,
) -> Result<(), ApplicationError> {
    match status {
        McpStatus::Ready => {
            let message = prompt.take().expect("a prompt is waiting for MCP");
            events
                .send(ApplicationEvent::Ux(UxEvent::MessageSubmitted(message)))
                .map_err(|_| {
                    ApplicationError::Output(
                        "Application stopped before the prompt was submitted".to_owned(),
                    )
                })?;
        }
        McpStatus::Connecting(_) => {}
        McpStatus::Failed(error) => return Err(error),
    }
    Ok(())
}
