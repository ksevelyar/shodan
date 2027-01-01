use std::{error::Error, io};

use shdn::agent::{AgentBuilder, Command, Message, Model, ProviderSelection, TurnOutcome, Update};

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Tags {
    building: bool,
    motorcycle: bool,
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn Error>> {
    let state_directory = std::env::args_os()
        .nth(1)
        .ok_or("usage: cargo run --example tagger -- <state-directory>")?;
    let working_directory = std::env::current_dir()?;
    let address =
        std::env::var("TAGGER_URL").unwrap_or_else(|_| "http://127.0.0.1:8080".to_owned());
    let image = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/features/fixtures/assets/akira.png"
    ))?;
    let (agent, input, mut updates) = AgentBuilder::new(
        state_directory,
        working_directory,
        ProviderSelection::Llama { address },
        Model {
            name: "muse-glimmer-tagger".to_owned(),
            thinking_level: None,
            image: true,
        },
    )
    .build()
    .await?;
    let task = tokio::spawn(agent.run());
    let response: Result<String, Box<dyn Error>> = async {
        input.send(Command::Submit(vec![
            Message::Text(
                "For each tag, return true only if the feature is visibly present. Return only a JSON object with boolean values for exactly these keys: \"building\", \"motorcycle\"."
                    .to_owned(),
            ),
            Message::Image(image),
        ]))?;
        loop {
            match updates.recv().await {
                Some(Update::TurnFinished(TurnOutcome::Completed { response, .. })) => {
                    break Ok(response);
                }
                Some(
                    Update::TurnFinished(TurnOutcome::Failed { error, .. })
                    | Update::CommandRejected(error)
                    | Update::Fatal(error),
                ) => {
                    break Err(error.into());
                }
                Some(Update::TurnFinished(TurnOutcome::Aborted)) => {
                    break Err(io::Error::other("the turn was aborted").into());
                }
                None => break Err(io::Error::other("the agent stopped before completing the turn").into()),
                _ => {}
            }
        }
    }
    .await;
    let _ = input.send(Command::Shutdown);
    let agent_result = task.await?;
    let response = response?;
    agent_result?;
    let tags: Tags = serde_json::from_str(&response)?;
    println!("building: {}", tags.building);
    println!("motorcycle: {}", tags.motorcycle);
    Ok(())
}
