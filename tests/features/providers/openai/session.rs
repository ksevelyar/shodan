use crate::features::support::{build_app_snapshot, build_test_app};
use crossterm::event::KeyCode;

use super::super::super::support::{
    RecordedProvider, read_bottom_line, read_history, receive_request, wait_for_tool_process_death,
    wait_for_tool_process_start,
};

#[tokio::test]
async fn user_views_openai_context_usage_after_restoring_session_and_switching_model() {
    let (address, _requests) = RecordedProvider::build_openai().start().await;
    let home = tempfile::tempdir().expect("the test home can be created");
    let session =
        super::super::super::support::get_project_session_path("26-01-01_00-00-00-000.jsonl");
    super::super::super::support::build_app_snapshot(home.path())
        .build_openai(&address)
        .build_file(
            session,
            include_str!("../../fixtures/sessions/user_restores_openai_context_usage.jsonl"),
        )
        .write()
        .expect("the application snapshot can be written");
    let mut application = super::super::super::support::build_test_app(home.path())
        .with_arguments(&["--session", "0"])
        .run();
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
    let (address, mut requests) = RecordedProvider::build_openai()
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
    assert_eq!(request.body["model"], "gpt-6.1-terra");
    assert_eq!(
        request.body["instructions"],
        crate::features::support::get_working_directory_message()
    );
    let tool_names: Vec<_> = request.body["tools"]
        .as_array()
        .expect("tools are present")
        .iter()
        .map(|tool| tool["name"].as_str().expect("tool has a name"))
        .collect();
    assert_eq!(tool_names.len(), 0);
    assert_eq!(request.body["store"], false);
    assert_eq!(request.body["stream"], true);
    assert_eq!(request.body["reasoning"]["effort"], "high");
    crate::features::support::send_response(&mut request).await;
    application
        .wait_for_screen(|screen| read_history(screen).contains("Hello, world!"))
        .await;
    application.send_message("What did you just say?");
    let mut request = receive_request(&mut requests).await;
    let input = request.body["input"]
        .as_array()
        .expect("conversation input is an array");
    assert!(input.iter().any(|message| message["role"] == "assistant"));
    crate::features::support::send_response(&mut request).await;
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
    let (address, mut requests) = RecordedProvider::build_openai()
        .with_response(include_str!("../../fixtures/openai/tool-call.txt"))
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
        .with_arguments(&["--tools", "read"])
        .run();
    application.send_message("Read the greeting file");
    let mut request = receive_request(&mut requests).await;
    let identifier = get_session_identifier(&request);
    crate::features::support::send_response(&mut request).await;
    let mut request = receive_request(&mut requests).await;
    assert_eq!(get_session_identifier(&request), identifier);
    crate::features::support::send_response(&mut request).await;
    application
        .wait_for_screen(|screen| read_bottom_line(screen).contains('⌛'))
        .await;
    application.send_message("What did the file say?");
    let mut request = receive_request(&mut requests).await;
    assert_eq!(get_session_identifier(&request), identifier);
    crate::features::support::send_response(&mut request).await;
}

#[tokio::test]
async fn user_aborts_running_command() {
    let recording =
        include_str!("../../fixtures/openai/session/user_aborts_running_command/response-1.txt");
    let (address, mut requests) = RecordedProvider::build_openai()
        .with_response(recording)
        .with_response(include_str!("../../fixtures/openai/chat.txt"))
        .start_paused()
        .await;
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_openai(&address)
        .write()
        .expect("the application snapshot can be written");
    let mut application = build_test_app(home.path())
        .with_arguments(&["--tools", "bash"])
        .run();
    application.send_message(
        "Use the bash tool to run exactly this command: sleep 31. After it finishes, say done.",
    );
    let mut request = receive_request(&mut requests).await;
    let response = recording
        .lines()
        .filter_map(|line| line.strip_prefix("data: "))
        .filter_map(|data| serde_json::from_str::<serde_json::Value>(data).ok())
        .find(|event| event["type"] == "response.completed")
        .expect("the recorded response is complete");
    crate::features::support::send_response(&mut request).await;
    wait_for_tool_process_start("sleep 31").await;
    application.press_key(KeyCode::Esc);
    let interruption = "The tool call was interrupted. Side effects are unknown.";
    let screen = application
        .wait_for_screen(|screen| read_history(screen).contains(interruption))
        .await;
    assert!(!read_history(&screen).contains("Request was aborted"));
    wait_for_tool_process_death("sleep 31").await;
    application.stop().await;
    super::super::super::support::wait_for_session_unlock(home.path()).await;
    let mut application = build_test_app(home.path())
        .with_arguments(&["--session", "0"])
        .run();
    application
        .wait_for_screen(|screen| read_history(screen).contains(interruption))
        .await;
    application.send_message("Continue");
    let request = receive_request(&mut requests).await;
    let input = request.body["input"]
        .as_array()
        .expect("conversation input is available");
    let output = response["response"]["output"]
        .as_array()
        .expect("recorded output is available");
    assert!(input.windows(output.len()).any(|items| items == output));
    let call = output
        .iter()
        .find(|item| item["type"] == "function_call" && item["name"] == "bash")
        .expect("the recorded response calls bash");
    assert!(
        input
            .iter()
            .any(|item| item["type"] == "function_call_output"
                && item["call_id"] == call["call_id"]
                && item["output"] == interruption)
    );
}

#[tokio::test]
async fn user_resumes_openai_conversation() {
    let (address, mut requests) = RecordedProvider::build_openai()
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
    let identifier = get_session_identifier(&request);
    crate::features::support::send_response(&mut request).await;
    application
        .wait_for_screen(|screen| read_bottom_line(screen).contains('⌛'))
        .await;
    application.stop().await;
    super::super::super::support::wait_for_session_unlock(home.path()).await;
    let application = build_test_app(home.path())
        .with_arguments(&["--session", "0"])
        .run();
    application.send_message("Continue");
    let mut request = receive_request(&mut requests).await;
    assert_eq!(get_session_identifier(&request), identifier);
    crate::features::support::send_response(&mut request).await;
}

#[tokio::test]
async fn user_starts_separate_openai_sessions() {
    let (address, mut requests) = RecordedProvider::build_openai()
        .with_response(include_str!("../../fixtures/openai/chat.txt"))
        .with_response(include_str!("../../fixtures/openai/chat.txt"))
        .start()
        .await;
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_openai(&address)
        .write()
        .expect("the application snapshot can be written");
    let mut identifiers = Vec::new();
    for message in ["First conversation", "Second conversation"] {
        let mut application = build_test_app(home.path()).run();
        application.send_message(message);
        let request = receive_request(&mut requests).await;
        identifiers.push(get_session_identifier(&request));
        application
            .wait_for_screen(|screen| read_bottom_line(screen).contains('⌛'))
            .await;
        application.stop().await;
    }
    assert_ne!(identifiers[0], identifiers[1]);
}

#[tokio::test]
async fn user_cycles_to_luna() {
    let (address, mut requests) = RecordedProvider::build_openai()
        .with_response(include_str!("../../fixtures/openai/luna.txt"))
        .start_paused()
        .await;
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_openai(&address)
        .write()
        .expect("the application snapshot can be written");
    let mut application = build_test_app(home.path()).run();
    application.press_control_key(' ');
    application
        .wait_for_screen(|screen| read_bottom_line(screen).contains("openai gpt-6-luna max"))
        .await;
    application.send_message("Greet me");
    let mut request = receive_request(&mut requests).await;
    assert_eq!(request.body["model"], "gpt-6-luna");
    assert_eq!(request.body["reasoning"]["effort"], "max");
    crate::features::support::send_response(&mut request).await;
    application
        .wait_for_screen(|screen| read_history(screen).contains("Hello, world!"))
        .await;
}

#[tokio::test]
async fn user_watches_openai_thinking() {
    let response = include_str!("../../fixtures/openai/thinking.txt");
    let end = response
        .find("event: response.output_text.delta")
        .expect("the response has streamed text");
    let (address, mut requests) = RecordedProvider::build_openai()
        .with_partial_response(response, [0..end, end..response.len()])
        .start_paused()
        .await;
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_openai(&address)
        .write()
        .expect("the application snapshot can be written");
    let mut application = build_test_app(home.path()).run();
    application.send_message("Solve the puzzle");
    let mut request = receive_request(&mut requests).await;
    crate::features::support::send_response(&mut request).await;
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
    crate::features::support::send_response(&mut request).await;
    application
        .wait_for_screen(|screen| read_bottom_line(screen).contains("↑46 ↓96 CH0%"))
        .await;
}

#[tokio::test]
async fn user_watches_separate_openai_thinking_blocks() {
    let (address, _requests) = RecordedProvider::build_openai()
        .with_response(include_str!("../../fixtures/openai/thinking_parts.txt"))
        .start()
        .await;
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_openai(&address)
        .write()
        .expect("the application snapshot can be written");
    let mut application = build_test_app(home.path()).run();
    application.send_message("Check line breaks");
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
    let (address, mut requests) = RecordedProvider::build_openai()
        .with_response(include_str!("../../fixtures/openai/thinking.txt"))
        .with_response(include_str!("../../fixtures/openai/continuation.txt"))
        .start_paused()
        .await;
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_openai(&address)
        .write()
        .expect("the application snapshot can be written");
    let mut application = build_test_app(home.path()).run();
    application.send_message("Solve the puzzle");
    let mut request = receive_request(&mut requests).await;
    crate::features::support::send_response(&mut request).await;
    application
        .wait_for_screen(|screen| read_bottom_line(screen).contains("↑46 ↓96 CH0%"))
        .await;
    application.send_message("Continue");
    let mut request = receive_request(&mut requests).await;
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
    crate::features::support::send_response(&mut request).await;
    application
        .wait_for_screen(|screen| read_bottom_line(screen).contains("↑79 ↓104 CH0%"))
        .await;
}

#[tokio::test]
async fn user_uses_tool_with_openai() {
    let (address, mut requests) = RecordedProvider::build_openai()
        .with_response(include_str!("../../fixtures/openai/tool-call.txt"))
        .with_response(include_str!("../../fixtures/openai/tool-result.txt"))
        .start_paused()
        .await;
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_openai(&address)
        .write()
        .expect("the application snapshot can be written");
    let mut application = build_test_app(home.path())
        .with_arguments(&["--tools", "read"])
        .run();
    application.send_message("Read the greeting file");
    let mut request = receive_request(&mut requests).await;
    crate::features::support::send_response(&mut request).await;
    let mut request = receive_request(&mut requests).await;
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
    crate::features::support::send_response(&mut request).await;
    application
        .wait_for_screen(|screen| read_history(screen).contains("Hello, Shodan!"))
        .await;
}

#[tokio::test]
async fn user_views_openai_usage() {
    let (address, _requests) = RecordedProvider::build_openai()
        .with_response(include_str!("../../fixtures/openai/chat.txt"))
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
        .wait_for_screen(|screen| read_bottom_line(screen).contains("↑13 ↓8 CH0%"))
        .await;
}
