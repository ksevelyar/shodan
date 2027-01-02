use std::error::Error;

use shdn::agent::{AgentBuilder, Message, Model, ProviderSelection};

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Tags {
    building: bool,
    motorcycle: bool,
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn Error>> {
    let address = std::env::var("LLAMA_URL").unwrap_or_else(|_| "http://127.0.0.1:8080".to_owned());
    let image = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/features/fixtures/assets/akira.png"
    ))?;
    let mut agent = AgentBuilder::new(
        ProviderSelection::Llama { address },
        Model {
            name: "muse-glimmer-tagger".to_owned(),
            thinking_level: None,
            image: true,
        },
    )
    .spawn()
    .await?;
    let response = agent
        .submit(vec![
            Message::Text(
                "For each tag, return true only if the feature is visibly present. Return only a JSON object with boolean values for exactly these keys: \"building\", \"motorcycle\"."
                    .to_owned(),
            ),
            Message::Image(image),
        ])
        .await;
    let shutdown = agent.shutdown().await;
    let tags: Tags = serde_json::from_str(&response?.0)?;
    shutdown?;
    println!("building: {}", tags.building);
    println!("motorcycle: {}", tags.motorcycle);
    Ok(())
}
