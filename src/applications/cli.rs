use std::io::Write;

use crate::{
    agent::{ApplicationError, Message, SubmitError},
    applications,
};

#[doc = "# Errors\nReturns an error if the prompt cannot be completed."]
pub async fn run(
    settings: super::configuration::LoadedSettings,
    prompt: String,
    benchmark: bool,
    mut output: impl Write,
) -> Result<(), ApplicationError> {
    let mut agent = settings.builder.spawn().await?;
    let response = agent.submit(vec![Message::Text(prompt)]).await;
    let shutdown = agent.shutdown().await;
    let result = match response {
        Ok((response, statistics)) => {
            if benchmark {
                applications::write_benchmark_report(&statistics, Ok(&response), &mut output)
            } else {
                output.write_all(response.as_bytes()).map_err(|error| {
                    ApplicationError::Output(format!("Failed to write response: {error}"))
                })?;
                if !response.ends_with('\n') {
                    writeln!(output).map_err(|error| {
                        ApplicationError::Output(format!("Failed to write response: {error}"))
                    })?;
                }
                Ok(())
            }
        }
        Err(SubmitError::Turn { error, statistics } | SubmitError::Agent { error, statistics }) => {
            if benchmark && let Some(statistics) = statistics {
                applications::write_benchmark_report(&statistics, Err(&error), &mut output)?;
            }
            Err(error)
        }
    };
    result.and(shutdown)
}
