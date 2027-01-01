use std::time::Duration;

use shdn::agent::{
    AgentBuilder, McpStatus, Model, ProviderSelection, TurnOutcome, Update, UxEvent,
};
use tokio::time::timeout;

use super::support::{RecordedProvider, receive_request};

#[tokio::test]
async fn developer_submits_message_to_embedded_agent() {
    let (address, mut provider) = RecordedProvider::build_llama()
        .with_response(include_str!(
            "fixtures/llama/watch_model_thinking/0001.response.txt"
        ))
        .start()
        .await;
    let directory = tempfile::tempdir().expect("the working directory can be created");
    let state = directory.path().join("agent-state");
    let (agent, input, mut updates) = AgentBuilder::new(
        &state,
        directory.path(),
        ProviderSelection::Llama { address },
        Model {
            name: "Qwen3.8-27B-UD-IQ4_XS".to_owned(),
            thinking_level: None,
            image: true,
        },
    )
    .with_tools(&["read".to_owned()])
    .with_system_prompt("Respond concisely.")
    .build()
    .await
    .expect("the agent can be built");
    let task = tokio::spawn(agent.run());

    let initial = timeout(Duration::from_secs(5), updates.recv())
        .await
        .expect("the agent reports its status")
        .expect("the agent is running");
    assert!(
        matches!(initial, Update::Started(display) if matches!(display.status.mcp, McpStatus::Ready))
    );
    input
        .send(UxEvent::MessageSubmitted("Hello".to_owned()))
        .expect("the agent receives the message");
    let request = receive_request(&mut provider).await;
    assert!(request.body.to_string().contains("Respond concisely."));
    let response = timeout(Duration::from_secs(5), async {
        loop {
            match updates.recv().await.expect("the agent continues running") {
                Update::TurnFinished(TurnOutcome::Completed { response, .. }) => break response,
                Update::Fatal(error) => panic!("the agent failed: {error}"),
                _ => {}
            }
        }
    })
    .await
    .expect("the agent completes the turn");
    assert_ne!(response, "");
    input
        .send(UxEvent::ExitRequested)
        .expect("the agent receives the exit request");
    task.await
        .expect("the agent task completes")
        .expect("the agent exits successfully");
    assert!(!state.join("settings.json").exists());
    assert!(!state.join("system-prompts").exists());
}

#[tokio::test]
async fn developer_selects_unknown_tool() {
    let directory = tempfile::tempdir().expect("the working directory can be created");
    let state = directory.path().join("agent-state");
    let result = AgentBuilder::new(
        &state,
        directory.path(),
        ProviderSelection::Llama {
            address: "http://127.0.0.1:8080".to_owned(),
        },
        Model {
            name: "model".to_owned(),
            thinking_level: None,
            image: true,
        },
    )
    .with_tools(&["unknown".to_owned()])
    .build()
    .await;

    assert!(
        matches!(result, Err(error) if error.to_string().contains("Unknown built-in tool: unknown"))
    );
}
