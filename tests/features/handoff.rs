use crate::features::support::{build_app_snapshot, build_test_app};
use crossterm::event::KeyCode;

use super::support::{RecordedProvider, read_bottom_line, read_screen, receive_request};

#[tokio::test]
async fn user_starts_without_handoff_request() {
    let home = tempfile::tempdir().expect("home directory can be created");
    let mut application = build_test_app(home.path()).run();
    application
        .wait_for_screen(|screen| read_bottom_line(screen).contains("llama"))
        .await;
    let request = std::fs::read_to_string(home.path().join(".shodan/handoff.md"))
        .expect("handoff request exists");
    for content in [
        "goal",
        "progress",
        "context",
        "next steps",
        "AGENTS.md",
        "discarded ideas",
    ] {
        assert!(request.contains(content), "missing {content}");
    }
}

#[tokio::test]
async fn user_starts_with_customized_handoff_request() {
    let home = tempfile::tempdir().expect("home directory can be created");
    let directory = home.path().join(".shodan");
    std::fs::create_dir_all(&directory).expect("configuration directory can be created");
    let path = directory.join("handoff.md");
    std::fs::write(&path, "Custom request\n").expect("handoff request can be written");
    let mut application = build_test_app(home.path()).run();
    application
        .wait_for_screen(|screen| read_bottom_line(screen).contains("llama"))
        .await;
    assert_eq!(
        std::fs::read_to_string(path).expect("handoff request is readable"),
        "Custom request\n"
    );
}

#[tokio::test]
async fn user_prepares_handoff_request() {
    let (address, mut requests) = RecordedProvider::build_llama()
        .with_response(include_str!(
            "fixtures/watch_model_thinking/llama/v1-responses/0001.response.txt"
        ))
        .start_paused()
        .await;
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_configuration(serde_json::json!({
        "default_provider": "llama",
        "providers": {"llama": {"address": address, "default_model": "model", "models": [{"name": "model"}]}}
    }))
        .write()
        .expect("the application snapshot can be written");
    let path = home.path().join(".shodan/handoff.md");
    std::fs::write(path, "Prepare handoff  \r\n").expect("handoff request can be written");
    let mut application = build_test_app(home.path()).run();
    application.enter_text("draft");
    application.press_control_key('s');
    application
        .wait_for_screen(|screen| {
            let text = read_screen(screen);
            text.contains("Prepare handoff") && text.contains("draft")
        })
        .await;
    application.enter_text(" edited");
    application.press_key(KeyCode::Enter);
    let request = receive_request(&mut requests).await;
    let messages = request.body["input"]
        .as_array()
        .expect("messages are an array");
    assert_eq!(
        messages.last().expect("message exists")["content"],
        "Prepare handoff\ndraft edited"
    );
}

#[tokio::test]
async fn user_cannot_read_handoff_request() {
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_configuration(serde_json::json!({
        "default_provider": "llama",
        "providers": {"llama": {"address": "http://127.0.0.1:8080", "default_model": "model", "models": [{"name": "model"}]}}
    }))
        .write()
        .expect("the application snapshot can be written");
    let mut application = build_test_app(home.path()).run();
    application
        .wait_for_screen(|screen| read_screen(screen).contains("model"))
        .await;
    std::fs::remove_file(home.path().join(".shodan/handoff.md"))
        .expect("handoff request can be removed");
    application.enter_text("draft");
    application.press_control_key('s');
    application
        .wait_for_screen(|screen| {
            let text = read_screen(screen);
            text.contains("Failed to read handoff request") && text.contains("draft")
        })
        .await;
}
