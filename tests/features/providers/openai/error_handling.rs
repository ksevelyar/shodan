use std::time::{Duration, Instant};

use crossterm::event::KeyCode;
use shodan::settings::build_settings;

use super::super::super::support::{
    RecordedProvider, create_openai_home, read_bottom_line, read_history, receive_request,
    run_test_application, send_response_bytes,
};

fn test_retry_delays() -> Vec<Duration> {
    [100, 200, 300].map(Duration::from_millis).to_vec()
}

#[tokio::test]
async fn user_sees_openai_bad_request_explanation() {
    let (address, mut requests) = RecordedProvider::new()
        .with_error_response()
        .start_openai()
        .await;
    let home = create_openai_home(&address);
    let settings =
        build_settings(home.path().to_owned(), Vec::new()).expect("the settings can be built");
    let mut application = run_test_application(settings);
    application.send_message("Greet me");
    receive_request(&mut requests).await;
    application
        .wait_for_screen(|screen| read_history(screen).contains("Request failed: Bad Request"))
        .await;
}

#[tokio::test]
async fn user_recovers_from_openai_server_overload() {
    let (address, mut requests) = RecordedProvider::new().start_openai().await;
    let home = create_openai_home(&address);
    let settings = build_settings(home.path().to_owned(), Vec::new())
        .expect("the settings can be built")
        .with_retry_delays(test_retry_delays());
    let mut application = run_test_application(settings);
    application.send_message("Greet me");
    let request = receive_request(&mut requests).await;
    let original_input = request.body.clone();
    let overload = include_str!("../../fixtures/openai/server-overload.txt");
    send_response_bytes(&request, overload).await;
    application
        .wait_for_screen(|screen| {
            let history = read_history(screen);
            history.contains("Our servers are currently overloaded")
                && history.contains("retry 1 of 3")
                && history.contains("353-second delay")
        })
        .await;
    let request = receive_request(&mut requests).await;
    assert_eq!(request.body, original_input);
    send_response_bytes(&request, overload).await;
    application
        .wait_for_screen(|screen| read_history(screen).contains("retry 2 of 3"))
        .await;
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
            history.contains("retry 1 of 3")
                && history.contains("retry 2 of 3")
                && history.contains("Hello, world!")
                && read_bottom_line(screen).contains('⏱')
        })
        .await;
    application.stop().await;
    super::super::super::support::wait_for_session_unlock(home.path()).await;
    let settings = build_settings(
        home.path().to_owned(),
        ["--session", "0"].map(str::to_owned),
    )
    .expect("the saved session can be selected");
    let mut application = run_test_application(settings);
    application
        .wait_for_screen(|screen| {
            let history = read_history(screen);
            history.contains("retry 1 of 3") && history.contains("retry 2 of 3")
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
        .wait_for_screen(|screen| read_bottom_line(screen).contains('⏱'))
        .await;
}

#[tokio::test]
async fn user_resumes_session_during_overload_retry() {
    let (address, mut requests) = RecordedProvider::new().start_openai().await;
    let home = create_openai_home(&address);
    let settings = build_settings(home.path().to_owned(), Vec::new())
        .expect("the settings can be built")
        .with_retry_delays(vec![Duration::from_secs(30)]);
    let mut application = run_test_application(settings);
    application.send_message("Greet me");
    let request = receive_request(&mut requests).await;
    send_response_bytes(
        &request,
        include_str!("../../fixtures/openai/server-overload.txt"),
    )
    .await;
    application
        .wait_for_screen(|screen| read_history(screen).contains("retry 1 of 1"))
        .await;
    application.stop().await;
    super::super::super::support::wait_for_session_unlock(home.path()).await;
    let settings = build_settings(
        home.path().to_owned(),
        ["--session", "0"].map(str::to_owned),
    )
    .expect("the saved session can be selected");
    let mut application = run_test_application(settings);
    application
        .wait_for_screen(|screen| read_history(screen).contains("retry 1 of 1"))
        .await;
    application.send_message("Continue");
    let request = receive_request(&mut requests).await;
    assert!(!request.body["input"].to_string().contains("Retrying"));
    send_response_bytes(&request, include_str!("../../fixtures/openai/chat.txt")).await;
    application
        .wait_for_screen(|screen| read_history(screen).contains("Hello, world!"))
        .await;
}

#[tokio::test]
async fn user_cancels_overload_retry() {
    let (address, mut requests) = RecordedProvider::new().start_openai().await;
    let home = create_openai_home(&address);
    let settings = build_settings(home.path().to_owned(), Vec::new())
        .expect("the settings can be built")
        .with_retry_delays(vec![Duration::from_secs(2); 3]);
    let mut application = run_test_application(settings);
    application.send_message("Greet me");
    let request = receive_request(&mut requests).await;
    send_response_bytes(
        &request,
        include_str!("../../fixtures/openai/server-overload.txt"),
    )
    .await;
    application
        .wait_for_screen(|screen| read_history(screen).contains("retry 1 of 3"))
        .await;
    application.press_key(KeyCode::Esc);
    application
        .wait_for_screen(|screen| {
            let history = read_history(screen);
            history.contains("retry 1 of 3") && history.contains("Request was aborted")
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

#[tokio::test]
async fn user_recovers_from_overload_after_completed_tool() {
    let (address, mut requests) = RecordedProvider::new().start_openai().await;
    let home = create_openai_home(&address);
    let settings = build_settings(home.path().to_owned(), Vec::new())
        .expect("the settings can be built")
        .with_retry_delays(test_retry_delays());
    let mut application = run_test_application(settings);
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
        .wait_for_screen(|screen| read_history(screen).contains("retry 1 of 3"))
        .await;
    let request = receive_request(&mut requests).await;
    assert_eq!(request.body, original_input);
    send_response_bytes(
        &request,
        include_str!("../../fixtures/openai/tool-result.txt"),
    )
    .await;
    application
        .wait_for_screen(|screen| read_bottom_line(screen).contains('⏱'))
        .await;
    application.stop().await;
    super::super::super::support::wait_for_session_unlock(home.path()).await;
    let settings = build_settings(
        home.path().to_owned(),
        ["--session", "0"].map(str::to_owned),
    )
    .expect("the saved session can be selected");
    let mut application = run_test_application(settings);
    application
        .wait_for_screen(|screen| read_history(screen).contains("retry 1 of 3"))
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

#[tokio::test]
async fn user_sees_overload_retries_exhausted() {
    let (address, mut requests) = RecordedProvider::new().start_openai().await;
    let home = create_openai_home(&address);
    let settings = build_settings(home.path().to_owned(), Vec::new())
        .expect("the settings can be built")
        .with_retry_delays(test_retry_delays());
    let mut application = run_test_application(settings);
    application.send_message("Greet me");
    let overload = include_str!("../../fixtures/openai/server-overload.txt");
    let request_timeout = Duration::from_secs(3);
    let retry_delays = test_retry_delays();
    let mut previous_failure: Option<Instant> = None;
    for retry_number in 0..=retry_delays.len() {
        let request = tokio::time::timeout(request_timeout, requests.recv())
            .await
            .expect("the provider request arrives")
            .expect("the provider remains available");
        if let Some(failed_at) = previous_failure {
            let timing_tolerance = Duration::from_millis(25);
            let minimum_delay = retry_delays[retry_number - 1].saturating_sub(timing_tolerance);
            assert!(failed_at.elapsed() >= minimum_delay);
        }
        previous_failure = Some(Instant::now());
        send_response_bytes(&request, overload).await;
        if retry_number < retry_delays.len() {
            let notice = format!("retry {} of {}", retry_number + 1, retry_delays.len());
            application
                .wait_for_screen(|screen| read_history(screen).contains(&notice))
                .await;
        }
    }
    application
        .wait_for_screen(|screen| {
            let history = read_history(screen);
            history.contains("Request failed after 3 retries")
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
