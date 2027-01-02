# Library
## Agent Builder
Configure a provider, model, working directory, persistent sessions, and prompt, then spawn the agent:

```rust,no_run
use shdn::agent::{AgentBuilder, Model, Prompt, ProviderSelection, ThinkingLevel};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let agent = AgentBuilder::new(
        ProviderSelection::Llama {
            address: "http://127.0.0.1:8080".to_owned(),
        },
        Model {
            name: "inkling2-code".to_owned(),
            thinking_level: Some(ThinkingLevel::Low),
            image: true,
        },
    )
    .with_working_directory(".")
    .with_persistent_sessions("./shodan-state")
    .with_prompt(Prompt {
        name: "reader".to_owned(),
        instructions: Some("Help the user explore the project.".to_owned()),
        tools: vec!["read".to_owned()],
        mcp_servers: vec![],
    })
    .spawn()
    .await?;

    agent.shutdown().await?;
    Ok(())
}
```

An embedded caller can configure MCP servers with `with_mcp_servers`, passing server names and commands as a map of `McpServer` values. Include the selected names in the prompt and set a working directory. `with_provider_state_directory` selects the provider credential directory; `with_provider_proxy` and `with_webpage_proxy` configure proxies separately.

## Operations
Start a fresh session, submit text and an image, and shut down the agent:

```rust,no_run
use shdn::agent::{Agent, Message, Prompt};

async fn classify(mut agent: Agent, image: Vec<u8>) -> Result<(), Box<dyn std::error::Error>> {
    agent.start_session(Prompt::default()).await?;
    let (response, _statistics) = agent.submit(vec![
        Message::Text("Describe this image.".to_owned()),
        Message::Image(image),
    ]).await?;
    println!("{}", response);
    agent.shutdown().await?;
    Ok(())
}
```

`submit` waits for configured MCP servers to connect before sending a request. A `SubmitError::Turn` reports a rejected or failed turn; the agent can continue. A `SubmitError::Agent` reports an agent failure. Either error includes statistics when a turn started. If a submission future is dropped, the next operation aborts the pending turn before continuing. Call `shutdown` to wait for the agent and report shutdown errors; dropping the agent aborts its task.

## Example: Image tagger
Run the example from a Shodan checkout with an image-capable llama.cpp model available as `muse-glimmer-tagger`:

```sh
LLAMA_URL=http://127.0.0.1:8080 cargo run --example tagger
```

`LLAMA_URL` defaults to `http://127.0.0.1:8080`. The example reads its image from the repository's test fixtures.
