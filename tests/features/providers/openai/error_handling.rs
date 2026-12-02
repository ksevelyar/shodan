use shodan::settings::build_settings;

use super::super::super::support::{
    RecordedProvider, create_openai_home, read_bottom_line, read_history, receive_request,
    run_test_application, send_response_bytes,
};

#[tokio::test]
async fn user_sees_openai_request_error() {
    let (address, mut requests) = RecordedProvider::new().start_openai().await;
    let home = create_openai_home(&address);
    let settings =
        build_settings(home.path().to_owned(), Vec::new()).expect("the settings can be built");
    let mut application = run_test_application(settings);
    application.send_message("Greet me");
    let request = receive_request(&mut requests).await;
    let response = include_str!("../../fixtures/openai/chat.txt");
    let end = response
        .find("event: response.output_text.done")
        .expect("the response has streamed text");
    send_response_bytes(&request, &response[..end]).await;
    drop(request);
    application
        .wait_for_screen(|screen| {
            super::super::super::support::read_screen(screen).contains("Request failed")
        })
        .await;
    application.send_message("Greet me again");
    let request = receive_request(&mut requests).await;
    send_response_bytes(&request, response).await;
    application
        .wait_for_screen(|screen| read_bottom_line(screen).contains("↑13 ↓8 CH0%"))
        .await;
}

#[tokio::test]
async fn user_recovers_from_openai_server_overload() {
    let (address, mut requests) = RecordedProvider::new().start_openai().await;
    let home = create_openai_home(&address);
    let settings =
        build_settings(home.path().to_owned(), Vec::new()).expect("the settings can be built");
    let mut application = run_test_application(settings);
    application.send_message("Greet me");
    let request = receive_request(&mut requests).await;
    send_response_bytes(
        &request,
        include_str!(
            "../../../../recordings/26-12-02_07-38-10-103/openai/v1-responses/0001.response.txt"
        ),
    )
    .await;
    application
        .wait_for_screen(|screen| {
            let history = read_history(screen);
            history.contains("Our servers are currently overloaded")
                && history.contains("retry 1 of 5")
                && history.contains("353-second delay")
        })
        .await;
    let request = receive_request(&mut requests).await;
    send_response_bytes(&request, include_str!("../../fixtures/openai/chat.txt")).await;
    application
        .wait_for_screen(|screen| read_history(screen).contains("Hello, world!"))
        .await;
    application.send_message("Continue");
    let request = receive_request(&mut requests).await;
    assert!(!request.body["input"].to_string().contains("Retrying"));
    send_response_bytes(
        &request,
        include_str!("../../fixtures/openai/continuation.txt"),
    )
    .await;
}
