use std::time::Duration;

use base64::Engine;
use shdn::agent::{
    AgentBuilder, McpServer, Message, Model, Prompt, ProviderSelection, SubmitError,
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
    .spawn()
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
    let mut agent = AgentBuilder::new(
        ProviderSelection::Llama { address },
        Model {
            name: "muse-glimmer-tagger".to_owned(),
            thinking_level: None,
            image: true,
        },
    )
    .spawn()
    .await
    .expect("the agent can be spawned");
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
            agent
                .start_session(Prompt::default())
                .await
                .expect("a new session starts");
        }
        let response = agent
            .submit(vec![
                Message::Text(prompt.to_owned()),
                Message::Image(image.to_vec()),
            ])
            .await
            .expect("the turn completes");
        let request = receive_request(&mut provider).await;
        assert_eq!(request.body["instructions"], "");
        assert_eq!(request.body["input"], expected_input);
        identities.push(request.headers["session_id"].clone());
        let tags: serde_json::Value =
            serde_json::from_str(&response.0).expect("the response contains JSON");
        assert_eq!(
            tags,
            serde_json::json!({"building": false, "motorcycle": true})
        );
    }
    assert_ne!(identities[0], identities[1]);
    agent
        .shutdown()
        .await
        .expect("the agent exits successfully");
}

#[tokio::test]
async fn developer_cancels_submission_and_starts_another() {
    let recording = include_str!("fixtures/llama/tag_akira/0001.response.txt");
    let (address, mut provider) = RecordedProvider::build_llama()
        .with_response(recording)
        .with_response(recording)
        .start_paused()
        .await;
    let mut agent = AgentBuilder::new(
        ProviderSelection::Llama { address },
        Model {
            name: "model".to_owned(),
            thinking_level: None,
            image: true,
        },
    )
    .spawn()
    .await
    .expect("the agent can be spawned");
    let mut first = Box::pin(agent.submit(vec![Message::Text("First".to_owned())]));
    let _first_request = tokio::select! {
        request = receive_request(&mut provider) => request,
        _ = &mut first => panic!("the first response is paused"),
    };
    drop(first);
    let mut second = Box::pin(agent.submit(vec![Message::Text("Second".to_owned())]));
    let mut request = timeout(Duration::from_secs(5), async {
        tokio::select! {
            request = receive_request(&mut provider) => request,
            result = &mut second => panic!("the second response is paused: {}", result.expect_err("the second turn did not complete")),
        }
    }).await.expect("the second request is sent");
    send_response(&mut request).await;
    timeout(Duration::from_secs(5), &mut second)
        .await
        .expect("the second turn completes")
        .expect("the second turn succeeds");
    drop(second);
    agent
        .shutdown()
        .await
        .expect("the agent exits successfully");
}

#[tokio::test]
async fn developer_continues_after_rejected_submission() {
    let (address, _provider) = RecordedProvider::build_llama()
        .with_response(include_str!("fixtures/llama/tag_akira/0001.response.txt"))
        .start()
        .await;
    let mut agent = AgentBuilder::new(
        ProviderSelection::Llama { address },
        Model {
            name: "model".to_owned(),
            thinking_level: None,
            image: true,
        },
    )
    .spawn()
    .await
    .expect("the agent can be spawned");
    assert!(matches!(
        agent.submit(vec![]).await,
        Err(SubmitError::Turn { .. })
    ));
    agent
        .submit(vec![Message::Text("Hello".to_owned())])
        .await
        .expect("the next submission completes");
    agent
        .shutdown()
        .await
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
    let mut agent = AgentBuilder::new(
        ProviderSelection::Llama { address },
        Model {
            name: "inkling2-code".to_owned(),
            thinking_level: None,
            image: true,
        },
    )
    .with_persistent_sessions(home.path().join(".shodan"))
    .with_working_directory(".")
    .spawn()
    .await
    .expect("the agent can be spawned");
    let image = include_bytes!("fixtures/assets/akira.png");
    agent
        .submit(vec![
            Message::Text("Describe this image".to_owned()),
            Message::Image(image.to_vec()),
        ])
        .await
        .expect("the first turn completes");
    receive_request(&mut provider).await;
    agent
        .shutdown()
        .await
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

#[tokio::test]
async fn developer_uses_mcp_server() {
    let (address, mut provider) = RecordedProvider::build_llama()
        .with_response(include_str!("fixtures/llama/tag_akira/0001.response.txt"))
        .start()
        .await;
    let home = tempfile::tempdir().expect("the working directory can be created");
    let server = super::support::MockedMcp::new(std::path::Path::new(
        super::support::BLENDER_TOOLS_TRANSCRIPT,
    ));
    let mut agent = AgentBuilder::new(
        ProviderSelection::Llama { address },
        Model {
            name: "model".to_owned(),
            thinking_level: None,
            image: true,
        },
    )
    .with_working_directory(home.path())
    .with_mcp_servers(std::collections::BTreeMap::from([(
        "blender".to_owned(),
        McpServer {
            command: server.command(),
        },
    )]))
    .with_prompt(Prompt {
        mcp_servers: vec!["blender".to_owned()],
        ..Prompt::default()
    })
    .spawn()
    .await
    .expect("the agent can be spawned");
    timeout(
        Duration::from_secs(10),
        agent.submit(vec![Message::Text("Hello".to_owned())]),
    )
    .await
    .expect("the server connects")
    .expect("the turn completes");
    let request = receive_request(&mut provider).await;
    assert!(
        request.body["tools"]
            .as_array()
            .expect("the tools are sent")
            .iter()
            .any(|tool| tool["name"] == "blender_execute_blender_code")
    );
    agent
        .shutdown()
        .await
        .expect("the agent exits successfully");
}

#[tokio::test]
async fn developer_sees_mcp_server_error() {
    let (address, mut provider) = RecordedProvider::build_llama().start().await;
    let home = tempfile::tempdir().expect("the working directory can be created");
    let mut agent = AgentBuilder::new(
        ProviderSelection::Llama { address },
        Model {
            name: "model".to_owned(),
            thinking_level: None,
            image: true,
        },
    )
    .with_working_directory(home.path())
    .with_mcp_servers(std::collections::BTreeMap::from([(
        "missing".to_owned(),
        McpServer {
            command: vec!["/nonexistent/mcp-server".to_owned()],
        },
    )]))
    .with_prompt(Prompt {
        mcp_servers: vec!["missing".to_owned()],
        ..Prompt::default()
    })
    .spawn()
    .await
    .expect("the agent can be spawned");
    let error = timeout(
        Duration::from_secs(10),
        agent.submit(vec![Message::Text("Hello".to_owned())]),
    )
    .await
    .expect("the connection fails")
    .expect_err("the submission is rejected");
    assert!(matches!(&error, SubmitError::Turn { .. }));
    assert!(error.to_string().contains("missing"));
    assert!(provider.try_recv().is_err());
    agent
        .shutdown()
        .await
        .expect("the agent exits successfully");
}
