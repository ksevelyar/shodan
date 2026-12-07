use crate::features::support::{build_app_snapshot, build_test_app};
use std::time::Duration;

use crossterm::event::KeyCode;

use super::super::super::support::{
    RecordedProvider, read_bottom_line, read_history, receive_request, send_response_bytes,
};

#[tokio::test]
async fn user_sees_openai_bad_request_explanation() {
    let (address, mut requests) = RecordedProvider::new()
        .with_error_response()
        .start_openai()
        .await;
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_openai(&address)
        .write()
        .expect("the application snapshot can be written");
    let mut application = build_test_app(home.path()).run();
    application.send_message("Greet me");
    receive_request(&mut requests).await;
    application
        .wait_for_screen(|screen| read_history(screen).contains("Request failed: Bad Request"))
        .await;
}

#[tokio::test(start_paused = true)]
async fn user_recovers_from_openai_server_overload() {
    let (address, mut requests) = RecordedProvider::new().start_openai().await;
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_openai(&address)
        .write()
        .expect("the application snapshot can be written");
    let mut application = build_test_app(home.path()).run();
    application.send_message("Greet me");
    let request = receive_request(&mut requests).await;
    let original_input = request.body.clone();
    let overload = include_str!("../../fixtures/openai/server-overload.txt");
    send_response_bytes(&request, overload).await;
    application
        .wait_for_screen(|screen| {
            let history = read_history(screen);
            history.contains("Our servers are currently overloaded")
                && history.contains("retry 1 of 5")
                && history.contains("353-second delay")
        })
        .await;
    tokio::time::advance(Duration::from_secs(4)).await;
    let request = receive_request(&mut requests).await;
    assert_eq!(request.body, original_input);
    send_response_bytes(&request, overload).await;
    application
        .wait_for_screen(|screen| read_history(screen).contains("retry 2 of 5"))
        .await;
    tokio::time::advance(Duration::from_secs(6)).await;
    let request_timeout = Duration::from_secs(8);
    let request = tokio::time::timeout(request_timeout, requests.recv())
        .await
        .expect("the second retry is sent")
        .expect("the provider remains available");
    assert_eq!(request.body, original_input);
    send_response_bytes(&request, include_str!("../../fixtures/openai/chat.txt")).await;
    application
        .wait_for_screen(|screen| {
            let history = read_history(screen);
            history.contains("retry 1 of 5")
                && history.contains("retry 2 of 5")
                && history.contains("Hello, world!")
                && read_bottom_line(screen).contains('⌛')
        })
        .await;
    application.stop().await;
    super::super::super::support::wait_for_session_unlock(home.path()).await;
    let mut application = build_test_app(home.path())
        .with_arguments(&["--session", "0"])
        .run();
    application
        .wait_for_screen(|screen| {
            let history = read_history(screen);
            history.contains("retry 1 of 5") && history.contains("retry 2 of 5")
        })
        .await;
    application.send_message("Continue");
    let request = receive_request(&mut requests).await;
    assert!(!request.body["input"].to_string().contains("Retrying"));
    send_response_bytes(
        &request,
        include_str!("../../fixtures/openai/continuation.txt"),
    )
    .await;
    application
        .wait_for_screen(|screen| read_bottom_line(screen).contains('⌛'))
        .await;
}

#[tokio::test(start_paused = true)]
async fn user_resumes_session_during_overload_retry() {
    let (address, mut requests) = RecordedProvider::new().start_openai().await;
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_openai(&address)
        .write()
        .expect("the application snapshot can be written");
    let mut application = build_test_app(home.path()).run();
    application.send_message("Greet me");
    let request = receive_request(&mut requests).await;
    send_response_bytes(
        &request,
        include_str!("../../fixtures/openai/server-overload.txt"),
    )
    .await;
    application
        .wait_for_screen(|screen| read_history(screen).contains("retry 1 of 5"))
        .await;
    application.stop().await;
    super::super::super::support::wait_for_session_unlock(home.path()).await;
    let mut application = build_test_app(home.path())
        .with_arguments(&["--session", "0"])
        .run();
    application
        .wait_for_screen(|screen| read_history(screen).contains("retry 1 of 5"))
        .await;
    application.send_message("Continue");
    let request = receive_request(&mut requests).await;
    assert!(!request.body["input"].to_string().contains("Retrying"));
    send_response_bytes(&request, include_str!("../../fixtures/openai/chat.txt")).await;
    application
        .wait_for_screen(|screen| read_history(screen).contains("Hello, world!"))
        .await;
}

#[tokio::test(start_paused = true)]
async fn user_cancels_overload_retry() {
    let (address, mut requests) = RecordedProvider::new().start_openai().await;
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_openai(&address)
        .write()
        .expect("the application snapshot can be written");
    let mut application = build_test_app(home.path()).run();
    application.send_message("Greet me");
    let request = receive_request(&mut requests).await;
    send_response_bytes(
        &request,
        include_str!("../../fixtures/openai/server-overload.txt"),
    )
    .await;
    application
        .wait_for_screen(|screen| read_history(screen).contains("retry 1 of 5"))
        .await;
    application.press_key(KeyCode::Esc);
    application
        .wait_for_screen(|screen| {
            let history = read_history(screen);
            history.contains("retry 1 of 5") && history.contains("Request was aborted")
        })
        .await;
    application.send_message("Greet me again");
    let request = receive_request(&mut requests).await;
    assert!(!request.body["input"].to_string().contains("Retrying"));
    send_response_bytes(&request, include_str!("../../fixtures/openai/chat.txt")).await;
    application
        .wait_for_screen(|screen| read_history(screen).contains("Hello, world!"))
        .await;
}

#[tokio::test(start_paused = true)]
async fn user_recovers_from_overload_after_completed_tool() {
    let (address, mut requests) = RecordedProvider::new().start_openai().await;
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_openai(&address)
        .write()
        .expect("the application snapshot can be written");
    let mut application = build_test_app(home.path())
        .with_arguments(&["--tools", "read"])
        .run();
    application.send_message("Read the greeting file");
    let request = receive_request(&mut requests).await;
    send_response_bytes(
        &request,
        include_str!("../../fixtures/openai/tool-call.txt"),
    )
    .await;
    let request = receive_request(&mut requests).await;
    let original_input = request.body.clone();
    send_response_bytes(
        &request,
        include_str!("../../fixtures/openai/server-overload.txt"),
    )
    .await;
    application
        .wait_for_screen(|screen| read_history(screen).contains("retry 1 of 5"))
        .await;
    tokio::time::advance(Duration::from_secs(4)).await;
    let request = receive_request(&mut requests).await;
    assert_eq!(request.body, original_input);
    send_response_bytes(
        &request,
        include_str!("../../fixtures/openai/tool-result.txt"),
    )
    .await;
    application
        .wait_for_screen(|screen| read_bottom_line(screen).contains('⌛'))
        .await;
    application.stop().await;
    super::super::super::support::wait_for_session_unlock(home.path()).await;
    let mut application = build_test_app(home.path())
        .with_arguments(&["--session", "0"])
        .run();
    application
        .wait_for_screen(|screen| read_history(screen).contains("retry 1 of 5"))
        .await;
    application.send_message("Continue");
    let request = receive_request(&mut requests).await;
    let input = request.body["input"]
        .as_array()
        .expect("the conversation input is an array");
    let previous_input = original_input["input"]
        .as_array()
        .expect("the earlier input is an array");
    assert!(input.starts_with(previous_input));
    assert!(
        input
            .iter()
            .any(|item| item["type"] == "function_call" && item["name"] == "read")
    );
    assert!(input.iter().any(|item| {
        item["type"] == "function_call_output"
            && item["output"]
                .as_str()
                .is_some_and(|output| output.contains("Hello, Shodan!"))
    }));
    assert!(!request.body["input"].to_string().contains("Retrying"));
    send_response_bytes(
        &request,
        include_str!("../../fixtures/openai/continuation.txt"),
    )
    .await;
}

#[tokio::test(start_paused = true)]
async fn user_sees_overload_retries_exhausted() {
    let (address, mut requests) = RecordedProvider::new().start_openai().await;
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_openai(&address)
        .write()
        .expect("the application snapshot can be written");
    let mut application = build_test_app(home.path()).run();
    application.send_message("Greet me");
    let overload = include_str!("../../fixtures/openai/server-overload.txt");
    for (retry_number, delay) in [4, 6, 8, 10, 12].into_iter().enumerate() {
        let request = receive_request(&mut requests).await;
        send_response_bytes(&request, overload).await;
        let notice = format!(
            "Retrying in {delay} seconds (retry {} of 5)",
            retry_number + 1
        );
        application
            .wait_for_screen(|screen| read_history(screen).contains(&notice))
            .await;
        tokio::time::advance(Duration::from_secs(delay)).await;
    }
    let request = receive_request(&mut requests).await;
    send_response_bytes(&request, overload).await;
    application
        .wait_for_screen(|screen| {
            let history = read_history(screen);
            history.contains("Request failed after 5 retries")
                && history.contains("Our servers are currently overloaded")
        })
        .await;
    application.send_message("Greet me again");
    let request = receive_request(&mut requests).await;
    send_response_bytes(&request, include_str!("../../fixtures/openai/chat.txt")).await;
    application
        .wait_for_screen(|screen| read_history(screen).contains("Hello, world!"))
        .await;
}
