use std::time::Duration;

use base64::Engine;
use shdn::agent::{
    AgentBuilder, Command, Message, Model, Prompt, ProviderSelection, TurnOutcome, Update,
};
use tokio::time::timeout;

use super::support::{
    RecordedProvider, build_app_snapshot, build_test_app, read_history, receive_request,
    send_response,
};

#[tokio::test]
async fn developer_selects_unknown_tool() {
    let result = AgentBuilder::new(
        ProviderSelection::Llama {
            address: "http://127.0.0.1:8080".to_owned(),
        },
        Model {
            name: "model".to_owned(),
            thinking_level: None,
            image: true,
        },
    )
    .with_prompt(Prompt {
        tools: vec!["unknown".to_owned()],
        ..Prompt::default()
    })
    .build()
    .await;

    assert!(
        matches!(result, Err(error) if error.to_string().contains("Unknown built-in tool: unknown"))
    );
}

#[tokio::test]
async fn developer_tags_images_in_independent_conversations() {
    let recording = include_str!("fixtures/llama/tag_akira/0001.response.txt");
    let (address, mut provider) = RecordedProvider::build_llama()
        .with_response(recording)
        .with_response(recording)
        .start()
        .await;
    let (agent, input, mut updates) = AgentBuilder::new(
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
    let encoded = base64::engine::general_purpose::STANDARD.encode(image);
    let expected_input = serde_json::json!([{
        "role": "user",
        "content": [
            {"type": "input_text", "text": prompt},
            {"type": "input_image", "image_url": format!("data:image/png;base64,{encoded}")}
        ]
    }]);
    let mut identities = Vec::new();
    for turn in 0..2 {
        if turn == 1 {
            input
                .send(Command::StartSession {
                    prompt: Prompt::default(),
                })
                .expect("the agent starts a conversation");
            timeout(Duration::from_secs(5), async {
                loop {
                    match updates.recv().await.expect("the agent continues running") {
                        Update::SessionRequestFinished => break,
                        Update::Fatal(error) | Update::CommandRejected(error) => {
                            panic!("the agent failed: {error}")
                        }
                        _ => {}
                    }
                }
            })
            .await
            .expect("the new conversation starts");
        }
        input
            .send(Command::Submit(vec![
                Message::Text(prompt.to_owned()),
                Message::Image(image.to_vec()),
            ]))
            .expect("the agent receives the messages");
        let request = receive_request(&mut provider).await;
        assert_eq!(request.body["instructions"], "");
        assert_eq!(request.body["input"], expected_input);
        identities.push(request.headers["session_id"].clone());
        let response = timeout(Duration::from_secs(5), async {
            loop {
                match updates.recv().await.expect("the agent continues running") {
                    Update::TurnFinished(TurnOutcome::Completed { response, .. }) => {
                        break response;
                    }
                    Update::TurnFinished(TurnOutcome::Failed { error, .. })
                    | Update::Fatal(error)
                    | Update::CommandRejected(error) => panic!("the agent failed: {error}"),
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
    }
    assert_ne!(identities[0], identities[1]);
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
    let (agent, input, mut updates) = AgentBuilder::new(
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
    let (agent, input, mut updates) = AgentBuilder::new(
        ProviderSelection::Llama { address },
        Model {
            name: "inkling2-code".to_owned(),
            thinking_level: None,
            image: true,
        },
    )
    .with_persistent_sessions(home.path().join(".shodan"))
    .with_working_directory(".")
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
