use std::time::Duration;

use base64::Engine;
use shdn::agent::{
    AgentBuilder, Command, McpStatus, Message, Model, ProviderSelection, TurnOutcome, Update,
};
use tokio::time::timeout;

use super::support::{
    RecordedProvider, build_app_snapshot, build_test_app, read_history, receive_request,
    send_response,
};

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
        .send(Command::Submit(vec![Message::Text("Hello".to_owned())]))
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
        .send(Command::Shutdown)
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

#[tokio::test]
async fn developer_submits_image_to_embedded_agent() {
    let (address, mut provider) = RecordedProvider::build_llama()
        .with_response(include_str!("fixtures/llama/tag_akira/0001.response.txt"))
        .start()
        .await;
    let directory = tempfile::tempdir().expect("the working directory can be created");
    let (agent, input, mut updates) = AgentBuilder::new(
        directory.path().join("agent-state"),
        directory.path(),
        ProviderSelection::Llama { address },
        Model {
            name: "muse-glimmer-tagger".to_owned(),
            thinking_level: None,
            image: true,
        },
    )
    .build()
    .await
    .expect("the agent can be built");
    let task = tokio::spawn(agent.run());
    let image = include_bytes!("fixtures/assets/akira.png");
    let prompt = "For each tag, return true only if the feature is visibly present. Return only a JSON object with boolean values for exactly these keys: \"building\", \"motorcycle\".";

    input
        .send(Command::Submit(vec![
            Message::Text(prompt.to_owned()),
            Message::Image(image.to_vec()),
        ]))
        .expect("the agent receives the messages");
    let request = receive_request(&mut provider).await;
    let content = request.body["input"][0]["content"]
        .as_array()
        .expect("the request contains text and image");
    assert_eq!(content.len(), 2);
    assert_eq!(content[0]["type"], "input_text");
    assert_eq!(content[0]["text"], prompt);
    assert_eq!(content[1]["type"], "input_image");
    let encoded = content[1]["image_url"]
        .as_str()
        .expect("the image is encoded as a data URL")
        .strip_prefix("data:image/png;base64,")
        .expect("the image is PNG");
    assert_eq!(
        base64::engine::general_purpose::STANDARD
            .decode(encoded)
            .expect("the image is encoded as base64"),
        image
    );
    let response = timeout(Duration::from_secs(5), async {
        loop {
            match updates.recv().await.expect("the agent continues running") {
                Update::TurnFinished(TurnOutcome::Completed { response, .. }) => break response,
                Update::Fatal(error) | Update::CommandRejected(error) => {
                    panic!("the agent failed: {error}")
                }
                _ => {}
            }
        }
    })
    .await
    .expect("the agent completes the turn");
    let tags: serde_json::Value =
        serde_json::from_str(&response).expect("the response contains JSON");
    assert_eq!(
        tags,
        serde_json::json!({"building": false, "motorcycle": true})
    );
    input
        .send(Command::Shutdown)
        .expect("the agent receives shutdown");
    task.await
        .expect("the agent task completes")
        .expect("the agent exits successfully");
}

#[tokio::test]
async fn developer_corrects_invalid_submission() {
    let (address, mut provider) = RecordedProvider::build_llama()
        .with_response(include_str!(
            "fixtures/llama/watch_model_thinking/0001.response.txt"
        ))
        .start()
        .await;
    let directory = tempfile::tempdir().expect("the working directory can be created");
    let (agent, input, mut updates) = AgentBuilder::new(
        directory.path().join("agent-state"),
        directory.path(),
        ProviderSelection::Llama { address },
        Model {
            name: "model".to_owned(),
            thinking_level: None,
            image: true,
        },
    )
    .build()
    .await
    .expect("the agent can be built");
    let task = tokio::spawn(agent.run());

    for (messages, expected) in [
        (vec![], "must contain a message"),
        (vec![Message::Image(vec![0])], "invalid image data"),
        (
            vec![Message::System("instructions".to_owned())],
            "Only text and image",
        ),
    ] {
        input
            .send(Command::Submit(messages))
            .expect("the agent receives the submission");
        let error = timeout(Duration::from_secs(5), async {
            loop {
                match updates.recv().await.expect("the agent continues running") {
                    Update::CommandRejected(error) => break error,
                    Update::Fatal(error) => panic!("the agent failed: {error}"),
                    _ => {}
                }
            }
        })
        .await
        .expect("the agent rejects the submission");
        assert!(error.to_string().contains(expected), "{error}");
    }

    input
        .send(Command::Submit(vec![Message::Text("Hello".to_owned())]))
        .expect("the agent receives the valid submission");
    receive_request(&mut provider).await;
    timeout(Duration::from_secs(5), async {
        loop {
            match updates.recv().await.expect("the agent continues running") {
                Update::TurnFinished(TurnOutcome::Completed { .. }) => break,
                Update::Fatal(error) | Update::CommandRejected(error) => {
                    panic!("the agent failed: {error}")
                }
                _ => {}
            }
        }
    })
    .await
    .expect("the agent completes the turn");
    input
        .send(Command::Shutdown)
        .expect("the agent receives shutdown");
    task.await
        .expect("the agent task completes")
        .expect("the agent exits successfully");
}

#[tokio::test]
async fn developer_submits_while_turn_is_active() {
    let (address, mut provider) = RecordedProvider::build_llama()
        .with_response(include_str!(
            "fixtures/llama/watch_model_thinking/0001.response.txt"
        ))
        .start_paused()
        .await;
    let directory = tempfile::tempdir().expect("the working directory can be created");
    let (agent, input, mut updates) = AgentBuilder::new(
        directory.path().join("agent-state"),
        directory.path(),
        ProviderSelection::Llama { address },
        Model {
            name: "model".to_owned(),
            thinking_level: None,
            image: true,
        },
    )
    .build()
    .await
    .expect("the agent can be built");
    let task = tokio::spawn(agent.run());
    input
        .send(Command::Submit(vec![Message::Text("First".to_owned())]))
        .expect("the agent receives the first submission");
    let mut request = receive_request(&mut provider).await;
    input
        .send(Command::Submit(vec![Message::Text("Second".to_owned())]))
        .expect("the agent receives the second submission");
    let error = timeout(Duration::from_secs(5), async {
        loop {
            match updates.recv().await.expect("the agent continues running") {
                Update::CommandRejected(error) => break error,
                Update::Fatal(error) => panic!("the agent failed: {error}"),
                _ => {}
            }
        }
    })
    .await
    .expect("the agent rejects the second submission");
    assert!(error.to_string().contains("turn is already in progress"));
    send_response(&mut request).await;
    timeout(Duration::from_secs(5), async {
        loop {
            match updates.recv().await.expect("the agent continues running") {
                Update::TurnFinished(TurnOutcome::Completed { .. }) => break,
                Update::Fatal(error) => panic!("the agent failed: {error}"),
                _ => {}
            }
        }
    })
    .await
    .expect("the first turn completes");
    input
        .send(Command::Shutdown)
        .expect("the agent receives shutdown");
    task.await
        .expect("the agent task completes")
        .expect("the agent exits successfully");
}

#[tokio::test]
async fn user_resumes_session_containing_image() {
    let (address, mut provider) = RecordedProvider::build_llama()
        .with_response(include_str!("fixtures/llama/tag_akira/0001.response.txt"))
        .with_response(include_str!("fixtures/llama/tag_akira/0001.response.txt"))
        .start()
        .await;
    let home = tempfile::tempdir().expect("the home directory can be created");
    build_app_snapshot(home.path())
        .build_llama(&address)
        .write()
        .expect("the application snapshot can be written");
    let working_directory = std::env::current_dir().expect("the working directory is accessible");
    let (agent, input, mut updates) = AgentBuilder::new(
        home.path().join(".shodan"),
        &working_directory,
        ProviderSelection::Llama { address },
        Model {
            name: "inkling2-code".to_owned(),
            thinking_level: None,
            image: true,
        },
    )
    .build()
    .await
    .expect("the agent can be built");
    let task = tokio::spawn(agent.run());
    let image = include_bytes!("fixtures/assets/akira.png");
    input
        .send(Command::Submit(vec![
            Message::Text("Describe this image".to_owned()),
            Message::Image(image.to_vec()),
        ]))
        .expect("the agent receives the image");
    receive_request(&mut provider).await;
    timeout(Duration::from_secs(5), async {
        loop {
            match updates.recv().await.expect("the agent continues running") {
                Update::TurnFinished(TurnOutcome::Completed { .. }) => break,
                Update::Fatal(error) | Update::CommandRejected(error) => {
                    panic!("the agent failed: {error}")
                }
                _ => {}
            }
        }
    })
    .await
    .expect("the first turn completes");
    input
        .send(Command::Shutdown)
        .expect("the agent receives shutdown");
    task.await
        .expect("the agent task completes")
        .expect("the agent exits successfully");

    let mut application = build_test_app(home.path())
        .with_arguments(&["--session", "0"])
        .run();
    application
        .wait_for_screen(|screen| read_history(screen).contains("[image]"))
        .await;
    application.send_message("What was in the image?");
    let request = receive_request(&mut provider).await;
    let content = request.body["input"][0]["content"]
        .as_array()
        .expect("the earlier turn contains text and image");
    assert_eq!(content[0]["text"], "Describe this image");
    let encoded = content[1]["image_url"]
        .as_str()
        .expect("the image is encoded as a data URL")
        .strip_prefix("data:image/png;base64,")
        .expect("the image is PNG");
    assert_eq!(
        base64::engine::general_purpose::STANDARD
            .decode(encoded)
            .expect("the image is base64"),
        image
    );
    application.stop().await;
}
