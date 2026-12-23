use crate::features::support::{build_app_snapshot, build_test_app};
use std::time::Duration;

use crossterm::event::KeyCode;

use super::super::super::support::{
    RecordedProvider, forward_proxy_connection, interrupt_response, read_bottom_line, read_history,
    receive_request, send_response,
};

#[tokio::test(start_paused = true)]
async fn user_recovers_from_temporary_chatgpt_user_unavailability() {
    let (address, mut requests) = RecordedProvider::build_openai()
        .with_error_response(
            axum::http::StatusCode::BAD_REQUEST,
            include_str!("../../fixtures/openai/user-unavailable.json"),
        )
        .with_response(include_str!("../../fixtures/openai/chat.txt"))
        .start_paused()
        .await;
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_openai(&address)
        .write()
        .expect("the application snapshot can be written");
    let mut application = build_test_app(home.path()).run();
    application.send_message("Greet me");
    let mut request = receive_request(&mut requests).await;
    let original_input = request.body.clone();
    send_response(&mut request).await;
    application
        .wait_for_screen(|screen| {
            let history = read_history(screen);
            history.contains("The ChatGPT user is temporarily unavailable")
                && history.contains("Retrying in 4 seconds")
        })
        .await;
    tokio::time::advance(Duration::from_secs(4)).await;
    let mut request = receive_request(&mut requests).await;
    assert_eq!(request.body, original_input);
    send_response(&mut request).await;
    application
        .wait_for_screen(|screen| read_history(screen).contains("Hello, world!"))
        .await;
}

#[tokio::test]
async fn user_sees_openai_bad_request_explanation() {
    let (address, _requests) = RecordedProvider::build_openai()
        .with_error_response(
            axum::http::StatusCode::BAD_REQUEST,
            include_str!("../../fixtures/openai/model-error.json"),
        )
        .start()
        .await;
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_openai(&address)
        .write()
        .expect("the application snapshot can be written");
    let mut application = build_test_app(home.path()).run();
    application.send_message("Greet me");
    application
        .wait_for_screen(|screen| read_history(screen).contains("Request failed: Bad Request"))
        .await;
}

#[tokio::test(start_paused = true)]
async fn interrupted_response_retried() {
    let response = include_str!("../../fixtures/openai/chat.txt");
    let content = response
        .find("\"delta\":\"Hello\"")
        .expect("the response contains text");
    let end = content
        + response[content..]
            .find("\n\n")
            .expect("the recorded event ends")
        + 2;
    let (address, mut requests) = RecordedProvider::build_openai()
        .with_partial_response(response, std::iter::once(0..end))
        .with_response(response)
        .start_paused()
        .await;
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_openai(&address)
        .write()
        .expect("the application snapshot can be written");
    let mut application = build_test_app(home.path()).run();
    application.send_message("Greet me");
    let mut request = receive_request(&mut requests).await;
    let original_input = request.body.clone();
    send_response(&mut request).await;
    application
        .wait_for_screen(|screen| read_history(screen).contains("Hello"))
        .await;
    interrupt_response(&request).await;
    application
        .wait_for_screen(|screen| {
            let history = read_history(screen);
            history.contains("Failed to read provider response") && history.contains("retry 1 of 5")
        })
        .await;
    tokio::time::advance(Duration::from_secs(4)).await;
    let mut request = receive_request(&mut requests).await;
    assert_eq!(request.body, original_input);
    send_response(&mut request).await;
    application
        .wait_for_screen(|screen| read_history(screen).contains("Hello, world!"))
        .await;
}

#[tokio::test(start_paused = true)]
async fn user_recovers_from_prematurely_ended_response() {
    let response = include_str!("../../fixtures/openai/chat.txt");
    let end = response.find("\n\n").expect("the recorded event ends") + 2;
    let (address, mut requests) = RecordedProvider::build_openai()
        .with_partial_response(response, std::iter::once(0..end))
        .with_response(response)
        .start_paused()
        .await;
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_openai(&address)
        .write()
        .expect("the application snapshot can be written");
    let mut application = build_test_app(home.path()).run();
    application.send_message("Greet me");
    let mut request = receive_request(&mut requests).await;
    let original_input = request.body.clone();
    send_response(&mut request).await;
    crate::features::support::close_response(&mut request);
    application
        .wait_for_screen(|screen| {
            let history = read_history(screen);
            history.contains("OpenAI response stream ended before completion")
                && history.contains("retry 1 of 5")
        })
        .await;
    tokio::time::advance(Duration::from_secs(4)).await;
    let mut request = receive_request(&mut requests).await;
    assert_eq!(request.body, original_input);
    send_response(&mut request).await;
    application
        .wait_for_screen(|screen| read_history(screen).contains("Hello, world!"))
        .await;
}

#[tokio::test(start_paused = true)]
async fn user_recovers_from_stalled_response() {
    let response =
        include_str!("../../fixtures/openai/user_recovers_from_stalled_response/0001.response.txt");
    let thinking_end = response
        .find("event: keepalive")
        .expect("the recording contains keepalives");
    let keepalive_header_end = thinking_end + "event: keepalive\n".len();
    let keepalive_end = keepalive_header_end
        + response[keepalive_header_end..]
            .find("\n\n")
            .expect("the keepalive event ends")
        + 2;
    let marker_end = keepalive_end + ": keep-alive\n\n".len();
    assert_eq!(&response[keepalive_end..marker_end], ": keep-alive\n\n");
    let (address, mut requests) = RecordedProvider::build_openai()
        .with_partial_response(
            response,
            [
                0..thinking_end,
                thinking_end..keepalive_header_end,
                keepalive_header_end..keepalive_end,
                keepalive_end..marker_end,
            ],
        )
        .with_response(include_str!("../../fixtures/openai/chat.txt"))
        .start_paused()
        .await;
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_openai(&address)
        .write()
        .expect("the application snapshot can be written");
    let mut application = build_test_app(home.path())
        .with_arguments(&["--record"])
        .run();
    application.send_message("Update documentation");
    let mut request = receive_request(&mut requests).await;
    let original_input = request.body.clone();
    send_response(&mut request).await;
    application
        .wait_for_screen(|screen| read_history(screen).contains("Inspecting documentation links"))
        .await;
    application.wait_recording(&response[..thinking_end]).await;
    send_response(&mut request).await;
    application
        .wait_recording(&response[..keepalive_header_end])
        .await;
    tokio::time::advance(Duration::from_secs(60)).await;
    send_response(&mut request).await;
    application.wait_recording(&response[..keepalive_end]).await;
    send_response(&mut request).await;
    application.wait_recording(&response[..marker_end]).await;
    tokio::time::advance(Duration::from_secs(61)).await;
    application
        .wait_for_screen(|screen| {
            let history = read_history(screen);
            history.to_lowercase().contains("stall") && history.contains("retry 1 of 5")
        })
        .await;
    tokio::time::advance(Duration::from_secs(4)).await;
    let mut request = receive_request(&mut requests).await;
    assert_eq!(request.body, original_input);
    send_response(&mut request).await;
    application
        .wait_for_screen(|screen| read_history(screen).contains("Hello, world!"))
        .await;
}

#[tokio::test(start_paused = true)]
async fn user_receives_slow_response_that_continues_making_progress() {
    let response = include_str!("../../fixtures/openai/chat.txt");
    let hello = response
        .find("\"delta\":\"Hello\"")
        .expect("hello is streamed");
    let hello_end = hello + response[hello..].find("\n\n").expect("the event ends") + 2;
    let comma = response
        .find("\"delta\":\",\"")
        .expect("a comma is streamed");
    let comma_end = comma + response[comma..].find("\n\n").expect("the event ends") + 2;
    let (address, mut requests) = RecordedProvider::build_openai()
        .with_partial_response(
            response,
            [
                0..hello_end,
                hello_end..comma_end,
                comma_end..response.len(),
            ],
        )
        .start_paused()
        .await;
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_openai(&address)
        .write()
        .expect("the application snapshot can be written");
    let mut application = build_test_app(home.path()).run();
    application.send_message("Greet me");
    let mut request = receive_request(&mut requests).await;
    send_response(&mut request).await;
    application
        .wait_for_screen(|screen| read_history(screen).contains("Hello"))
        .await;
    tokio::time::advance(Duration::from_secs(80)).await;
    send_response(&mut request).await;
    application
        .wait_for_screen(|screen| read_history(screen).contains("Hello,"))
        .await;
    tokio::time::advance(Duration::from_secs(80)).await;
    send_response(&mut request).await;
    application
        .wait_for_screen(|screen| {
            let history = read_history(screen);
            history.contains("Hello, world!") && !history.contains("Retrying")
        })
        .await;
}

#[tokio::test(start_paused = true)]
async fn user_receives_slow_tool_call_that_continues_making_progress() {
    let workspace = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/features/fixtures/assets/workspace/project"
    );
    let response = include_str!("../../fixtures/openai/tool-call.txt");
    let first_delta = response
        .find("event: response.function_call_arguments.delta")
        .expect("the recording contains tool arguments");
    let first_end = first_delta
        + response[first_delta..]
            .find("\n\n")
            .expect("the event ends")
        + 2;
    let second_delta = first_end
        + response[first_end..]
            .find("event: response.function_call_arguments.delta")
            .expect("the recording contains more tool arguments");
    let second_header_end = second_delta + "event: response.function_call_arguments.delta\n".len();
    let second_end = second_delta
        + response[second_delta..]
            .find("\n\n")
            .expect("the event ends")
        + 2;
    let third_delta = second_end
        + response[second_end..]
            .find("event: response.function_call_arguments.delta")
            .expect("the recording contains another tool argument");
    let third_header_end = third_delta + "event: response.function_call_arguments.delta\n".len();
    let (address, mut requests) = RecordedProvider::build_openai()
        .with_partial_response(
            response,
            [
                0..first_end,
                first_end..second_header_end,
                second_header_end..second_end,
                second_end..third_header_end,
                third_header_end..response.len(),
            ],
        )
        .with_response(include_str!("../../fixtures/openai/tool-result.txt"))
        .start_paused()
        .await;
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_openai(&address)
        .write()
        .expect("the application snapshot can be written");
    let mut application = build_test_app(home.path())
        .with_arguments(&[
            "--working-directory",
            workspace,
            "--record",
            "--tools",
            "read",
        ])
        .run();
    application.send_message("Read the greeting");
    let mut request = receive_request(&mut requests).await;
    send_response(&mut request).await;
    application.wait_recording(&response[..first_end]).await;
    send_response(&mut request).await;
    application
        .wait_recording(&response[..second_header_end])
        .await;
    tokio::time::advance(Duration::from_secs(80)).await;
    send_response(&mut request).await;
    application.wait_recording(&response[..second_end]).await;
    send_response(&mut request).await;
    application
        .wait_recording(&response[..third_header_end])
        .await;
    tokio::time::advance(Duration::from_secs(80)).await;
    send_response(&mut request).await;
    let mut request = receive_request(&mut requests).await;
    assert!(
        request.body["input"]
            .as_array()
            .expect("input is present")
            .iter()
            .any(|item| item["type"] == "function_call_output")
    );
    send_response(&mut request).await;
    application
        .wait_for_screen(|screen| {
            let history = read_history(screen);
            history.contains("Hello, Shodan!") && !history.contains("retry 1 of 5")
        })
        .await;
}

#[tokio::test(start_paused = true)]
async fn failed_proxy_request_retried() {
    let home = tempfile::tempdir().expect("the test home can be created");
    let (address, mut requests) = RecordedProvider::build_openai()
        .with_response(include_str!("../../fixtures/openai/chat.txt"))
        .start_paused()
        .await;
    let server_address = address
        .trim_start_matches("http://")
        .parse()
        .expect("the server address is valid");
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("the proxy binds");
    let proxy_address = listener.local_addr().expect("the proxy has an address");
    let (connections, mut received_connections) = tokio::sync::mpsc::unbounded_channel();
    let proxy = tokio::spawn(async move {
        let (connection, _) = listener
            .accept()
            .await
            .expect("the proxy receives a connection");
        drop(connection);
        while let Ok((connection, _)) = listener.accept().await {
            tokio::spawn(forward_proxy_connection(
                connection,
                server_address,
                connections.clone(),
            ));
        }
    });
    build_app_snapshot(home.path())
        .build_openai(&address)
        .write()
        .expect("the snapshot can be written");
    let settings_path = home.path().join(".shodan/settings.json");
    let mut configuration: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&settings_path).expect("settings exist"))
            .expect("settings are valid");
    configuration["proxy"] =
        serde_json::json!({"url": format!("socks5h://{proxy_address}"), "providers": ["openai"]});
    std::fs::write(settings_path, configuration.to_string())
        .expect("the configuration can be written");
    let mut application = build_test_app(home.path()).run();
    application.send_message("Hello");
    application
        .wait_for_screen(|screen| {
            let history = read_history(screen);
            history.contains("Request through the configured proxy failed")
                && history.contains("retry 1 of 5")
        })
        .await;
    tokio::time::advance(Duration::from_secs(4)).await;
    let mut request = receive_request(&mut requests).await;
    crate::features::support::send_response(&mut request).await;
    application
        .wait_for_screen(|screen| read_history(screen).contains("Hello, world!"))
        .await;
    received_connections
        .recv()
        .await
        .expect("the retry reaches the proxy");
    proxy.abort();
}

#[tokio::test(start_paused = true)]
async fn user_recovers_from_openai_server_overload() {
    let (address, mut requests) = RecordedProvider::build_openai()
        .with_response(include_str!("../../fixtures/openai/server-overload.txt"))
        .with_response(include_str!("../../fixtures/openai/server-overload.txt"))
        .with_response(include_str!("../../fixtures/openai/chat.txt"))
        .with_response(include_str!("../../fixtures/openai/continuation.txt"))
        .start_paused()
        .await;
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_openai(&address)
        .write()
        .expect("the application snapshot can be written");
    let mut application = build_test_app(home.path()).run();
    application.send_message("Greet me");
    let mut request = receive_request(&mut requests).await;
    let original_input = request.body.clone();
    send_response(&mut request).await;
    application
        .wait_for_screen(|screen| {
            let history = read_history(screen);
            history.contains("Our servers are currently overloaded")
                && history.contains("retry 1 of 5")
                && history.contains("353-second delay")
        })
        .await;
    tokio::time::advance(Duration::from_secs(4)).await;
    let mut request = receive_request(&mut requests).await;
    assert_eq!(request.body, original_input);
    send_response(&mut request).await;
    application
        .wait_for_screen(|screen| read_history(screen).contains("retry 2 of 5"))
        .await;
    tokio::time::advance(Duration::from_secs(6)).await;
    let request_timeout = Duration::from_secs(8);
    let mut request = tokio::time::timeout(request_timeout, requests.recv())
        .await
        .expect("the second retry is sent")
        .expect("the provider remains available");
    assert_eq!(request.body, original_input);
    send_response(&mut request).await;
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
    let mut request = receive_request(&mut requests).await;
    assert!(!request.body["input"].to_string().contains("Retrying"));
    send_response(&mut request).await;
    application
        .wait_for_screen(|screen| read_bottom_line(screen).contains('⌛'))
        .await;
}

#[tokio::test(start_paused = true)]
async fn user_resumes_session_during_overload_retry() {
    let (address, mut requests) = RecordedProvider::build_openai()
        .with_response(include_str!("../../fixtures/openai/server-overload.txt"))
        .with_response(include_str!("../../fixtures/openai/chat.txt"))
        .start_paused()
        .await;
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_openai(&address)
        .write()
        .expect("the application snapshot can be written");
    let mut application = build_test_app(home.path()).run();
    application.send_message("Greet me");
    let mut request = receive_request(&mut requests).await;
    crate::features::support::send_response(&mut request).await;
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
    let mut request = receive_request(&mut requests).await;
    assert!(!request.body["input"].to_string().contains("Retrying"));
    crate::features::support::send_response(&mut request).await;
    application
        .wait_for_screen(|screen| read_history(screen).contains("Hello, world!"))
        .await;
}

#[tokio::test(start_paused = true)]
async fn user_cancels_overload_retry() {
    let (address, mut requests) = RecordedProvider::build_openai()
        .with_response(include_str!("../../fixtures/openai/server-overload.txt"))
        .with_response(include_str!("../../fixtures/openai/chat.txt"))
        .start_paused()
        .await;
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_openai(&address)
        .write()
        .expect("the application snapshot can be written");
    let mut application = build_test_app(home.path()).run();
    application.send_message("Greet me");
    let mut request = receive_request(&mut requests).await;
    crate::features::support::send_response(&mut request).await;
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
    let mut request = receive_request(&mut requests).await;
    assert!(!request.body["input"].to_string().contains("Retrying"));
    crate::features::support::send_response(&mut request).await;
    application
        .wait_for_screen(|screen| read_history(screen).contains("Hello, world!"))
        .await;
}

#[tokio::test(start_paused = true)]
async fn user_recovers_from_overload_after_completed_tool() {
    let workspace = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/features/fixtures/assets/workspace/project"
    );
    let (address, mut requests) = RecordedProvider::build_openai()
        .with_response(include_str!("../../fixtures/openai/tool-call.txt"))
        .with_response(include_str!("../../fixtures/openai/server-overload.txt"))
        .with_response(include_str!("../../fixtures/openai/tool-result.txt"))
        .with_response(include_str!("../../fixtures/openai/continuation.txt"))
        .start_paused()
        .await;
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_openai(&address)
        .write()
        .expect("the application snapshot can be written");
    let mut application = build_test_app(home.path())
        .with_arguments(&["--working-directory", workspace, "--tools", "read"])
        .run();
    application.send_message("Read the greeting file");
    let mut request = receive_request(&mut requests).await;
    crate::features::support::send_response(&mut request).await;
    let mut request = receive_request(&mut requests).await;
    let original_input = request.body.clone();
    crate::features::support::send_response(&mut request).await;
    application
        .wait_for_screen(|screen| read_history(screen).contains("retry 1 of 5"))
        .await;
    tokio::time::advance(Duration::from_secs(4)).await;
    let mut request = receive_request(&mut requests).await;
    assert_eq!(request.body, original_input);
    crate::features::support::send_response(&mut request).await;
    application
        .wait_for_screen(|screen| read_bottom_line(screen).contains('⌛'))
        .await;
    application.stop().await;
    super::super::super::support::wait_for_session_unlock(home.path()).await;
    let mut application = build_test_app(home.path())
        .with_arguments(&["--working-directory", workspace, "--session", "0"])
        .run();
    application
        .wait_for_screen(|screen| read_history(screen).contains("retry 1 of 5"))
        .await;
    application.send_message("Continue");
    let mut request = receive_request(&mut requests).await;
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
    crate::features::support::send_response(&mut request).await;
}

#[tokio::test(start_paused = true)]
async fn user_sees_overload_retries_exhausted() {
    let (address, mut requests) = RecordedProvider::build_openai()
        .with_response(include_str!("../../fixtures/openai/server-overload.txt"))
        .with_response(include_str!("../../fixtures/openai/server-overload.txt"))
        .with_response(include_str!("../../fixtures/openai/server-overload.txt"))
        .with_response(include_str!("../../fixtures/openai/server-overload.txt"))
        .with_response(include_str!("../../fixtures/openai/server-overload.txt"))
        .with_response(include_str!("../../fixtures/openai/server-overload.txt"))
        .with_response(include_str!("../../fixtures/openai/chat.txt"))
        .start_paused()
        .await;
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_openai(&address)
        .write()
        .expect("the application snapshot can be written");
    let mut application = build_test_app(home.path()).run();
    application.send_message("Greet me");
    for (retry_number, delay) in [4, 6, 8, 10, 12].into_iter().enumerate() {
        let mut request = receive_request(&mut requests).await;
        send_response(&mut request).await;
        let notice = format!(
            "Retrying in {delay} seconds (retry {} of 5)",
            retry_number + 1
        );
        application
            .wait_for_screen(|screen| read_history(screen).contains(&notice))
            .await;
        tokio::time::advance(Duration::from_secs(delay)).await;
    }
    let mut request = receive_request(&mut requests).await;
    send_response(&mut request).await;
    application
        .wait_for_screen(|screen| {
            let history = read_history(screen);
            history.contains("Request failed after 5 retries")
                && history.contains("Our servers are currently overloaded")
        })
        .await;
    application.send_message("Greet me again");
    let mut request = receive_request(&mut requests).await;
    send_response(&mut request).await;
    application
        .wait_for_screen(|screen| read_history(screen).contains("Hello, world!"))
        .await;
}
