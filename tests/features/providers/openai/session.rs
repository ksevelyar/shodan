use shodan::settings::build_settings;

use super::super::super::support::{
    RecordedProvider, create_openai_home, read_bottom_line, read_history, receive_request,
    run_test_application, send_response_bytes,
};

#[tokio::test]
async fn user_views_openai_context_usage_after_restoring_session_and_switching_model() {
    let (address, mut requests) = RecordedProvider::new().start_openai().await;
    let home = create_openai_home(&address);
    let settings = build_settings(home.path().to_owned(), Vec::new()).expect("settings are valid");
    let mut application = run_test_application(settings);
    application.send_message("Greet me");
    let request = receive_request(&mut requests).await;
    send_response_bytes(&request, include_str!("../../fixtures/openai/chat.txt")).await;
    application
        .wait_for_screen(|screen| read_bottom_line(screen).contains("↑13 ↓8 CH0% CX0%/272k"))
        .await;
    application.send_message("Continue");
    let request = receive_request(&mut requests).await;
    send_response_bytes(
        &request,
        include_str!("../../fixtures/openai/continuation.txt"),
    )
    .await;
    application
        .wait_for_screen(|screen| read_bottom_line(screen).contains("↑46 ↓16 CH0% CX0%/272k"))
        .await;
    application.stop().await;
    super::super::super::support::wait_for_session_unlock(home.path()).await;
    let settings = build_settings(
        home.path().to_owned(),
        ["--session", "0"].map(str::to_owned),
    )
    .expect("session can be restored");
    let mut application = run_test_application(settings);
    application
        .wait_for_screen(|screen| read_bottom_line(screen).contains("↑46 ↓16 CH0% CX0%/272k"))
        .await;
    application.press_control_key(' ');
    application
        .wait_for_screen(|screen| {
            let status = read_bottom_line(screen);
            status.contains("CX0%/272k") && status.contains("gpt-6-luna")
        })
        .await;
}

#[tokio::test]
async fn user_chats_with_default_openai_model() {
    let (address, mut requests) = RecordedProvider::new().start_openai().await;
    let home = create_openai_home(&address);
    let settings =
        build_settings(home.path().to_owned(), Vec::new()).expect("the settings can be built");
    let mut application = run_test_application(settings);
    application.send_message("Greet me");
    let request = receive_request(&mut requests).await;
    assert_eq!(request.body["model"], "gpt-6.1-terra");
    assert_eq!(request.body["instructions"], "");
    let tool_names: Vec<_> = request.body["tools"]
        .as_array()
        .expect("tools are present")
        .iter()
        .map(|tool| tool["name"].as_str().expect("tool has a name"))
        .collect();
    assert_eq!(
        tool_names,
        [
            "bash", "edit", "fetch", "find", "grep", "ls", "read", "write"
        ]
    );
    assert_eq!(request.body["store"], false);
    assert_eq!(request.body["stream"], true);
    assert_eq!(request.body["reasoning"]["effort"], "high");
    send_response_bytes(&request, include_str!("../../fixtures/openai/chat.txt")).await;
    application
        .wait_for_screen(|screen| read_history(screen).contains("Hello, world!"))
        .await;
    application.send_message("What did you just say?");
    let request = receive_request(&mut requests).await;
    let input = request.body["input"]
        .as_array()
        .expect("conversation input is an array");
    assert!(input.iter().any(|message| message["role"] == "assistant"));
    send_response_bytes(
        &request,
        include_str!("../../fixtures/openai/continuation.txt"),
    )
    .await;
    application
        .wait_for_screen(|screen| read_bottom_line(screen).contains("↑46 ↓16 CH0%"))
        .await;
}

fn get_session_identifier(request: &super::super::super::support::CapturedRequest) -> String {
    let identifier = request
        .headers
        .get("session_id")
        .expect("the request identifies the session")
        .to_str()
        .expect("the session identifier is valid text");
    assert_ne!(identifier, "");
    identifier.to_owned()
}

#[tokio::test]
async fn user_continues_openai_conversation_with_tool() {
    let (address, mut requests) = RecordedProvider::new().start_openai().await;
    let home = create_openai_home(&address);
    let settings =
        build_settings(home.path().to_owned(), Vec::new()).expect("the settings can be built");
    let mut application = run_test_application(settings);
    application.send_message("Read the greeting file");
    let request = receive_request(&mut requests).await;
    let identifier = get_session_identifier(&request);
    send_response_bytes(
        &request,
        include_str!("../../fixtures/openai/tool-call.txt"),
    )
    .await;
    let request = receive_request(&mut requests).await;
    assert_eq!(get_session_identifier(&request), identifier);
    send_response_bytes(
        &request,
        include_str!("../../fixtures/openai/tool-result.txt"),
    )
    .await;
    application
        .wait_for_screen(|screen| read_bottom_line(screen).contains('⏱'))
        .await;
    application.send_message("What did the file say?");
    let request = receive_request(&mut requests).await;
    assert_eq!(get_session_identifier(&request), identifier);
    send_response_bytes(
        &request,
        include_str!("../../fixtures/openai/continuation.txt"),
    )
    .await;
}

#[tokio::test]
async fn user_resumes_openai_conversation() {
    let (address, mut requests) = RecordedProvider::new().start_openai().await;
    let home = create_openai_home(&address);
    let settings =
        build_settings(home.path().to_owned(), Vec::new()).expect("the settings can be built");
    let mut application = run_test_application(settings);
    application.send_message("Greet me");
    let request = receive_request(&mut requests).await;
    let identifier = get_session_identifier(&request);
    send_response_bytes(&request, include_str!("../../fixtures/openai/chat.txt")).await;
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
    let application = run_test_application(settings);
    application.send_message("Continue");
    let request = receive_request(&mut requests).await;
    assert_eq!(get_session_identifier(&request), identifier);
    send_response_bytes(
        &request,
        include_str!("../../fixtures/openai/continuation.txt"),
    )
    .await;
}

#[tokio::test]
async fn user_starts_separate_openai_sessions() {
    let (address, mut requests) = RecordedProvider::new().start_openai().await;
    let home = create_openai_home(&address);
    let mut identifiers = Vec::new();
    for message in ["First conversation", "Second conversation"] {
        let settings =
            build_settings(home.path().to_owned(), Vec::new()).expect("the settings can be built");
        let mut application = run_test_application(settings);
        application.send_message(message);
        let request = receive_request(&mut requests).await;
        identifiers.push(get_session_identifier(&request));
        send_response_bytes(&request, include_str!("../../fixtures/openai/chat.txt")).await;
        application
            .wait_for_screen(|screen| read_bottom_line(screen).contains('⏱'))
            .await;
        application.stop().await;
    }
    assert_ne!(identifiers[0], identifiers[1]);
}

#[tokio::test]
async fn user_cycles_to_luna() {
    let (address, mut requests) = RecordedProvider::new().start_openai().await;
    let home = create_openai_home(&address);
    let settings =
        build_settings(home.path().to_owned(), Vec::new()).expect("the settings can be built");
    let mut application = run_test_application(settings);
    application.press_control_key(' ');
    application
        .wait_for_screen(|screen| read_bottom_line(screen).contains("openai gpt-6-luna max"))
        .await;
    application.send_message("Greet me");
    let request = receive_request(&mut requests).await;
    assert_eq!(request.body["model"], "gpt-6-luna");
    assert_eq!(request.body["reasoning"]["effort"], "max");
    send_response_bytes(&request, include_str!("../../fixtures/openai/luna.txt")).await;
    application
        .wait_for_screen(|screen| read_history(screen).contains("Hello, world!"))
        .await;
}

#[tokio::test]
async fn user_watches_openai_thinking() {
    let (address, mut requests) = RecordedProvider::new().start_openai().await;
    let home = create_openai_home(&address);
    let settings =
        build_settings(home.path().to_owned(), Vec::new()).expect("the settings can be built");
    let mut application = run_test_application(settings);
    application.send_message("Solve the puzzle");
    let request = receive_request(&mut requests).await;
    let response = include_str!("../../fixtures/openai/thinking.txt");
    let end = response
        .find("event: response.output_text.delta")
        .expect("the response has streamed text");
    send_response_bytes(&request, &response[..end]).await;
    let screen = application
        .wait_for_screen(|screen| read_history(screen).contains("Calculating lamb total"))
        .await;
    let row = (0..screen.area.height)
        .find(|&row| {
            (0..screen.area.width)
                .map(|column| screen[(column, row)].symbol())
                .collect::<String>()
                .trim()
                == "Calculating lamb total"
        })
        .expect("the formatted thinking is visible");
    for column in 0.."Calculating lamb total".len() {
        let column = u16::try_from(column).expect("the thinking fits in the terminal");
        assert_eq!(
            screen[(column, row)].fg,
            ratatui::style::Color::Rgb(94, 107, 133)
        );
        assert!(
            screen[(column, row)]
                .modifier
                .contains(ratatui::style::Modifier::BOLD)
        );
    }
    send_response_bytes(&request, &response[end..]).await;
    application
        .wait_for_screen(|screen| read_bottom_line(screen).contains("↑46 ↓96 CH0%"))
        .await;
}

#[tokio::test]
async fn user_watches_separate_openai_thinking_blocks() {
    let (address, mut requests) = RecordedProvider::new().start_openai().await;
    let home = create_openai_home(&address);
    let settings =
        build_settings(home.path().to_owned(), Vec::new()).expect("the settings can be built");
    let mut application = run_test_application(settings);
    application.send_message("Check line breaks");
    let request = receive_request(&mut requests).await;
    send_response_bytes(
        &request,
        include_str!("../../fixtures/openai/thinking_parts.txt"),
    )
    .await;
    let screen = application
        .wait_for_screen(|screen| read_history(screen).contains("Checking thinking line breaks"))
        .await;
    let rows: Vec<String> = (0..screen.area.height)
        .map(|row| {
            (0..screen.area.width)
                .map(|column| screen[(column, row)].symbol())
                .collect::<String>()
                .trim()
                .to_owned()
        })
        .collect();
    let first = rows
        .iter()
        .position(|row| row == "Checking markdown line breaks")
        .expect("the first thinking block is formatted");
    assert_eq!(rows[first + 1], "");
    assert_eq!(rows[first + 2], "Checking thinking line breaks");
    for row in [first, first + 2] {
        let row = u16::try_from(row).expect("the thinking fits in the terminal");
        assert!(
            screen[(0, row)]
                .modifier
                .contains(ratatui::style::Modifier::BOLD)
        );
    }
}

#[tokio::test]
async fn user_continues_after_openai_thinking() {
    let (address, mut requests) = RecordedProvider::new().start_openai().await;
    let home = create_openai_home(&address);
    let settings =
        build_settings(home.path().to_owned(), Vec::new()).expect("the settings can be built");
    let mut application = run_test_application(settings);
    application.send_message("Solve the puzzle");
    let request = receive_request(&mut requests).await;
    send_response_bytes(&request, include_str!("../../fixtures/openai/thinking.txt")).await;
    application
        .wait_for_screen(|screen| read_bottom_line(screen).contains("↑46 ↓96 CH0%"))
        .await;
    application.send_message("Continue");
    let request = receive_request(&mut requests).await;
    assert!(
        request.body["input"]
            .as_array()
            .expect("the input is an array")
            .iter()
            .any(|item| item["type"] == "reasoning"
                && item["encrypted_content"]
                    .as_str()
                    .is_some_and(|content| !content.is_empty()))
    );
    send_response_bytes(
        &request,
        include_str!("../../fixtures/openai/continuation.txt"),
    )
    .await;
    application
        .wait_for_screen(|screen| read_bottom_line(screen).contains("↑79 ↓104 CH0%"))
        .await;
}

#[tokio::test]
async fn user_uses_tool_with_openai() {
    let (address, mut requests) = RecordedProvider::new().start_openai().await;
    let home = create_openai_home(&address);
    let settings =
        build_settings(home.path().to_owned(), Vec::new()).expect("the settings can be built");
    let mut application = run_test_application(settings);
    application.send_message("Read the greeting file");
    let request = receive_request(&mut requests).await;
    send_response_bytes(
        &request,
        include_str!("../../fixtures/openai/tool-call.txt"),
    )
    .await;
    let request = receive_request(&mut requests).await;
    let input = request.body["input"]
        .as_array()
        .expect("conversation input is an array");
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
    send_response_bytes(
        &request,
        include_str!("../../fixtures/openai/tool-result.txt"),
    )
    .await;
    application
        .wait_for_screen(|screen| read_history(screen).contains("Hello, Shodan!"))
        .await;
}

#[tokio::test]
async fn user_views_openai_usage() {
    let (address, mut requests) = RecordedProvider::new().start_openai().await;
    let home = create_openai_home(&address);
    let settings =
        build_settings(home.path().to_owned(), Vec::new()).expect("the settings can be built");
    let mut application = run_test_application(settings);
    application.send_message("Greet me");
    let request = receive_request(&mut requests).await;
    send_response_bytes(&request, include_str!("../../fixtures/openai/chat.txt")).await;
    application
        .wait_for_screen(|screen| read_bottom_line(screen).contains("↑13 ↓8 CH0%"))
        .await;
}
