use std::io::Write;

use tokio::sync::mpsc;

use crate::{
    agent::{
        AgentInput, ApplicationError, Command, Display, McpStatus, Message, TurnOutcome, Update,
    },
    applications,
};

pub(crate) async fn run_single_prompt(
    prompt: String,
    benchmark: bool,
    events: AgentInput,
    mut updates: mpsc::UnboundedReceiver<Update>,
    output: &mut impl Write,
) -> Result<(), ApplicationError> {
    let mut prompt = Some(prompt);
    while let Some(update) = updates.recv().await {
        match update {
            Update::Started(Display { status, .. }) | Update::Status(status)
                if prompt.is_some() =>
            {
                submit_when_ready(&mut prompt, status.mcp, &events)?;
            }
            Update::TurnFinished(TurnOutcome::Completed {
                response,
                statistics,
            }) => {
                if benchmark {
                    return applications::write_benchmark_report(
                        &statistics,
                        Ok(&response),
                        output,
                    );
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
                    applications::write_benchmark_report(&statistics, Err(&error), output)?;
                }
                return Err(error);
            }
            Update::TurnFinished(TurnOutcome::Aborted) => {
                return Err(ApplicationError::Provider("Request was aborted".to_owned()));
            }
            Update::Fatal(error) | Update::CommandRejected(error) => return Err(error),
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
    events: &AgentInput,
) -> Result<(), ApplicationError> {
    match status {
        McpStatus::Ready => {
            let message = prompt.take().expect("a prompt is waiting for MCP");
            events
                .send(Command::Submit(vec![Message::Text(message)]))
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

#[doc = "# Errors\nReturns an error if the prompt cannot be completed."]
pub async fn run(
    settings: super::configuration::LoadedSettings,
    prompt: String,
    benchmark: bool,
    mut output: impl Write,
) -> Result<(), ApplicationError> {
    let (agent, events, updates) = settings.builder.build().await?;
    let frontend = run_single_prompt(prompt, benchmark, events, updates, &mut output);
    super::run_agent(agent, frontend).await
}
