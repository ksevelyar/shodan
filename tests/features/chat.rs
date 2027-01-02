use crate::features::support::{build_app_snapshot, build_test_app};
use std::time::Duration;

use super::support::{
    ASTEROIDS_PLAN_PROMPT, RecordedProvider, assert_received_messages, get_tool_output,
    read_bottom_line, read_history, read_screen, receive_request, receive_request_or_error,
    send_response, wait_for_response_disconnect, wait_for_tool_process_death,
    wait_for_tool_process_start,
};
use crossterm::event::{KeyCode, MouseButton, MouseEventKind};
use ratatui::style::{Color, Modifier};

const CONCURRENT_TOOLS_RESPONSE: &str =
    include_str!("fixtures/llama/benchmark_tool_batch/0001.response.txt");
const CONCURRENT_TOOLS_FOLLOWUP: &str =
    include_str!("fixtures/llama/benchmark_tool_batch/0002.response.txt");
static CONCURRENT_COMMANDS: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

#[tokio::test]
async fn user_copies_selected_text_with_configured_clipboard_command() {
    let (server_address, _requests) = RecordedProvider::build_llama().start().await;
    let home = tempfile::tempdir().expect("the test home can be created");
    let clipboard_path = home.path().join("clipboard");
    build_app_snapshot(home.path())
        .build_configuration(serde_json::json!({
            "default_provider": "llama",
            "providers": {
                "llama": {
                    "address": server_address,
                    "default_model": "model",
                    "models": [
                        {
                            "name": "model"
                        }
                    ]
                }
            },
            "clipboard_command": [
                "sh",
                "-c",
                "cat > \"$1\"",
                "clipboard",
                clipboard_path
            ]
        }))
        .write()
        .expect("the application snapshot can be written");
    let mut application = build_test_app(home.path()).run();
    application.enter_text("clipboard text");
    application
        .wait_for_screen(|screen| read_screen(screen).contains("clipboard text"))
        .await;
    application.scroll_mouse(MouseEventKind::Down(MouseButton::Left), 1, 21);
    application.scroll_mouse(MouseEventKind::Drag(MouseButton::Left), 9, 21);
    application.scroll_mouse(MouseEventKind::Up(MouseButton::Left), 9, 21);
    let clipboard_timeout = Duration::from_secs(5);
    tokio::time::timeout(clipboard_timeout, async {
        loop {
            if let Ok(text) = std::fs::read_to_string(&clipboard_path)
                && text == "clipboard"
            {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("the command receives the selected text");
}

#[tokio::test]
async fn user_copies_multiple_lines() {
    let (server_address, _requests) = RecordedProvider::build_llama()
        .with_response(include_str!(
            "fixtures/llama/watch_model_thinking/0001.response.txt"
        ))
        .start_paused()
        .await;
    let home = tempfile::tempdir().expect("the test home can be created");
    let clipboard_path = home.path().join("clipboard");
    build_app_snapshot(home.path())
        .build_configuration(serde_json::json!({
        "default_provider": "llama",
        "providers": {"llama": {"address": server_address, "default_model": "model", "models": [{"name": "model"}]}},
        "clipboard_command": ["sh", "-c", "cat > \"$1\"", "clipboard", clipboard_path]
    }))
        .write()
        .expect("the application snapshot can be written");
    let mut application = build_test_app(home.path())
        .with_terminal_size(160, 24)
        .run();
    application.paste_text("```\nfirst  line\n\n  界 second\n```");
    application.press_key(KeyCode::Enter);
    let screen = application
        .wait_for_screen(|screen| read_history(screen).contains("second"))
        .await;
    let first_row = (0..screen.area.height)
        .find(|&row| {
            (0..screen.area.width)
                .map(|column| screen[(column, row)].symbol())
                .collect::<String>()
                .trim()
                == "first  line"
        })
        .expect("the first line is visible");
    let last_row = first_row + 2;
    application.scroll_mouse(MouseEventKind::Down(MouseButton::Left), 159, last_row);
    application.scroll_mouse(MouseEventKind::Drag(MouseButton::Left), 0, first_row);
    application.scroll_mouse(MouseEventKind::Up(MouseButton::Left), 0, first_row);
    application
        .wait_for_screen(|screen| {
            let highlight = Color::Rgb(213, 170, 42);
            screen[(0, first_row)].bg == highlight
                && screen[(5, first_row)].bg == highlight
                && screen[(10, first_row)].bg == highlight
                && screen[(11, first_row)].bg != highlight
                && screen[(159, first_row)].bg != highlight
                && screen[(0, first_row + 1)].bg != highlight
                && screen[(0, last_row)].bg == highlight
                && screen[(2, last_row)].bg == highlight
                && screen[(10, last_row)].bg == highlight
                && screen[(11, last_row)].bg != highlight
                && screen[(159, last_row)].bg != highlight
        })
        .await;
    tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            if std::fs::read_to_string(&clipboard_path)
                .is_ok_and(|text| text == "first  line\n\n  界 second")
            {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("the clipboard receives the lines without trailing spaces");
}

#[tokio::test]
async fn user_copies_highlighted_text() {
    let (server_address, _requests) = RecordedProvider::build_llama()
        .with_response(include_str!(
            "fixtures/llama/watch_model_thinking/0001.response.txt"
        ))
        .start_paused()
        .await;
    let home = tempfile::tempdir().expect("the test home can be created");
    let clipboard_path = home.path().join("clipboard");
    build_app_snapshot(home.path())
        .build_configuration(serde_json::json!({
        "default_provider": "llama",
        "providers": {"llama": {"address": server_address, "default_model": "model", "models": [{"name": "model"}]}},
        "clipboard_command": ["sh", "-c", "cat > \"$1\"", "clipboard", clipboard_path]
    }))
        .write()
        .expect("the application snapshot can be written");
    let mut application = build_test_app(home.path()).run();
    application.send_message("*plain*");
    let screen = application
        .wait_for_screen(|screen| read_history(screen).contains("plain"))
        .await;
    let row = (0..screen.area.height)
        .find(|&row| {
            (0..screen.area.width)
                .map(|column| screen[(column, row)].symbol())
                .collect::<String>()
                .trim()
                == "plain"
        })
        .expect("the message is visible");
    application.scroll_mouse(MouseEventKind::Down(MouseButton::Left), 0, row);
    application.scroll_mouse(MouseEventKind::Drag(MouseButton::Left), 4, row);
    application.scroll_mouse(MouseEventKind::Up(MouseButton::Left), 4, row);
    tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            if std::fs::read_to_string(&clipboard_path).is_ok_and(|text| text == "plain") {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("the clipboard receives the displayed text");
}

#[tokio::test]
async fn user_reads_markdown_in_message() {
    let (server_address, _requests) = RecordedProvider::build_llama()
        .with_response(include_str!(
            "fixtures/llama/watch_model_thinking/0001.response.txt"
        ))
        .start_paused()
        .await;
    let application_home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(application_home.path())
        .build_configuration(serde_json::json!({
        "default_provider": "llama",
        "providers": {"llama": {"address": server_address, "default_model": "model", "models": [{"name": "model"}]}}
    }))
        .write()
        .expect("the application snapshot can be written");
    let mut application = build_test_app(application_home.path()).run();
    application.send_message("## Heading **bold** *plain* `code` [link](https://example.com)");
    let screen = application
        .wait_for_screen(|screen| {
            read_history(screen).contains("## Heading bold plain code https://example.com")
        })
        .await;
    let row = (0..screen.area.height)
        .find(|&row| {
            (0..screen.area.width)
                .map(|column| screen[(column, row)].symbol())
                .collect::<String>()
                .contains("## Heading bold plain code")
        })
        .expect("the message is visible");
    assert!(screen[(0, row)].modifier.contains(Modifier::BOLD));
    assert!(screen[(11, row)].modifier.contains(Modifier::BOLD));
    assert!(!screen[(16, row)].modifier.contains(Modifier::ITALIC));
    assert_eq!(screen[(22, row)].fg, Color::Rgb(213, 170, 42));
}

#[tokio::test]
async fn user_reads_numbered_list_with_nested_bullets() {
    let (server_address, _requests) = RecordedProvider::build_llama()
        .with_response(include_str!(
            "fixtures/llama/watch_model_thinking/0001.response.txt"
        ))
        .start_paused()
        .await;
    let application_home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(application_home.path())
        .build_configuration(serde_json::json!({
        "default_provider": "llama",
        "providers": {"llama": {"address": server_address, "default_model": "model", "models": [{"name": "model"}]}}
    }))
        .write()
        .expect("the application snapshot can be written");
    let mut application = build_test_app(application_home.path())
        .with_terminal_size(120, 40)
        .run();
    application.send_message("## Plan\n\n1. First item\n   - Nested item\n   * Another item\n   + Final item\n2. Last item\n\n10) Another list\n\n> - Quoted item");
    let screen = application
        .wait_for_screen(|screen| read_history(screen).contains("> - Quoted item"))
        .await;
    let row_with = |text: &str| {
        (0..screen.area.height)
            .find(|row| {
                (0..screen.area.width)
                    .map(|column| screen[(column, *row)].symbol())
                    .collect::<String>()
                    .contains(text)
            })
            .expect("the list item is visible")
    };
    let heading = row_with("## Plan");
    let yellow = screen[(0, heading)].fg;
    assert_eq!(yellow, Color::Rgb(213, 170, 42));
    for (text, marker_column, marker_length) in [
        ("1. First item", 0, 2),
        ("- Nested item", 3, 1),
        ("* Another item", 3, 1),
        ("+ Final item", 3, 1),
        ("2. Last item", 0, 2),
        ("10) Another list", 0, 3),
        ("> - Quoted item", 2, 1),
    ] {
        let row = row_with(text);
        for column in marker_column..marker_column + marker_length {
            assert_eq!(screen[(column, row)].fg, yellow);
        }
        assert_eq!(
            screen[(marker_column + marker_length + 1, row)].fg,
            Color::Rgb(200, 195, 185)
        );
    }
}

#[tokio::test]
async fn user_reads_markdown_in_model_response() {
    let (server_address, mut requests) = RecordedProvider::build_llama()
        .with_response(include_str!(
            "fixtures/llama/start_session_and_scroll_through_long_response/0001.response.txt"
        ))
        .start()
        .await;
    let application_home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(application_home.path())
        .build_configuration(serde_json::json!({
        "default_provider": "llama",
        "providers": {"llama": {"address": server_address, "default_model": "model", "models": [{"name": "model"}]}}
    }))
        .write()
        .expect("the application snapshot can be written");
    let mut application = build_test_app(application_home.path())
        .with_terminal_size(120, 200)
        .run();
    application.send_message("Write a plan");
    receive_request(&mut requests).await;
    let screen = application
        .wait_for_screen(|screen| {
            read_history(screen).contains("### 5. User collects all debris")
                && read_bottom_line(screen).contains('⌛')
        })
        .await;
    let row = (0..screen.area.height)
        .find(|&row| {
            (0..screen.area.width)
                .map(|column| screen[(column, row)].symbol())
                .collect::<String>()
                .contains("### 5. User collects all debris")
        })
        .expect("the heading is visible");
    assert!(screen[(0, row)].modifier.contains(Modifier::BOLD));
    assert_eq!(screen[(0, row)].fg, Color::Rgb(213, 170, 42));
    let list_row = (0..screen.area.height)
        .rfind(|&row| {
            (0..screen.area.width)
                .map(|column| screen[(column, row)].symbol())
                .collect::<String>()
                .starts_with("- A player ship")
        })
        .expect("the model list is visible");
    assert_eq!(screen[(0, list_row)].fg, Color::Rgb(213, 170, 42));
    assert_eq!(screen[(2, list_row)].fg, Color::Rgb(200, 195, 185));
}

#[tokio::test]
async fn user_reads_code_block() {
    let (server_address, _requests) = RecordedProvider::build_llama()
        .with_response(include_str!(
            "fixtures/llama/watch_model_thinking/0001.response.txt"
        ))
        .start_paused()
        .await;
    let application_home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(application_home.path())
        .build_configuration(serde_json::json!({
        "default_provider": "llama",
        "providers": {"llama": {"address": server_address, "default_model": "model", "models": [{"name": "model"}]}}
    }))
        .write()
        .expect("the application snapshot can be written");
    let mut application = build_test_app(application_home.path()).run();
    application.paste_text("```rust\nfn main() {}\n```");
    application.press_key(KeyCode::Enter);
    let screen = application
        .wait_for_screen(|screen| read_history(screen).contains("fn main() {}"))
        .await;
    assert!(!read_history(&screen).contains("```"));
    let row = (0..screen.area.height)
        .find(|&row| {
            (0..screen.area.width)
                .map(|column| screen[(column, row)].symbol())
                .collect::<String>()
                .contains("fn main() {}")
        })
        .expect("the code is visible");
    assert_ne!(screen[(0, row)].fg, Color::Reset);
}

#[tokio::test]
async fn user_toggles_raw_model_responses() {
    let home = tempfile::tempdir().expect("the test home can be created");
    let session = super::support::get_project_session_path("26-01-01_00-00-00-000.jsonl");
    let messages = [
        serde_json::json!({"system_message": {"timestamp": "2026-01-01T00:00:00Z", "session_identifier": "c2a8871e-1601-4c72-9726-856625934a7a", "system_prompt_name": "blank", "content": "", "tools": [], "mcp_servers": [], "tool_definitions": []}}),
        serde_json::json!({"user_message": {"timestamp": "2026-01-01T00:00:01Z", "content": [{"text": "**Show code**"}], "provider": "llama", "model": "inkling2-code"}}),
        serde_json::json!({"response": {
            "timestamp": "2026-01-01T00:00:02Z",
            "content": "```rust\nfn main() {}\n```\n\n| Name | Value |\n| --- | --- |\n| answer | 42 |",
            "thinking": "", "tool_calls": [], "provider_output": [],
            "statistics": {"input_tokens": 0, "cached_tokens": 0, "output_tokens": 0, "usage_available": false, "response_duration": null, "cost": null}
        }}),
    ];
    let contents = messages
        .iter()
        .map(serde_json::Value::to_string)
        .collect::<Vec<_>>()
        .join("\n")
        + "\n";
    build_app_snapshot(home.path())
        .build_llama("http://127.0.0.1:8080")
        .build_file(session, contents)
        .write()
        .expect("the application snapshot can be written");
    let mut application = build_test_app(home.path())
        .with_arguments(&["--session", "0"])
        .run();
    let screen = application
        .wait_for_screen(|screen| read_history(screen).contains("answer  42"))
        .await;
    assert!(read_history(&screen).contains("fn main() {}"));
    assert!(!read_history(&screen).contains("```"));
    application.press_control_key('r');
    let screen = application
        .wait_for_screen(|screen| read_history(screen).contains("```rust"))
        .await;
    let history = read_history(&screen);
    assert!(history.contains("| Name | Value |"));
    assert!(history.contains("| --- | --- |"));
    assert!(history.contains("Show code"));
    assert!(!history.contains("**Show code**"));
    application.press_control_key('r');
    let screen = application
        .wait_for_screen(|screen| read_history(screen).contains("answer  42"))
        .await;
    assert!(!read_history(&screen).contains("```"));
}

#[tokio::test]
async fn user_reads_long_hyphenated_text() {
    let (server_address, _requests) = RecordedProvider::build_llama()
        .with_response(include_str!(
            "fixtures/llama/watch_model_thinking/0001.response.txt"
        ))
        .start_paused()
        .await;
    let application_home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(application_home.path())
        .build_configuration(serde_json::json!({
            "default_provider": "llama",
            "providers": {
                "llama": {
                    "address": server_address,
                    "default_model": "model",
                    "models": [
                        {
                            "name": "model"
                        }
                    ]
                }
            }
        }))
        .write()
        .expect("the application snapshot can be written");
    let mut application = build_test_app(application_home.path()).run();
    let message = format!(
        "{}-{}-{}",
        "a".repeat(110),
        "b".repeat(130),
        "c".repeat(110)
    );
    application.send_message(&message);
    application
        .wait_for_screen(|screen| {
            let history: String = read_history(screen)
                .chars()
                .filter(|character| !character.is_whitespace())
                .collect();
            history.contains(&message)
        })
        .await;
}

#[tokio::test]
async fn user_aborts_model_response() {
    let response = include_str!(
        "fixtures/llama/start_session_and_scroll_through_long_response/0001.response.txt"
    );
    let content = response
        .find("\"delta\":\"##")
        .expect("the recorded response starts its content");
    let end = content
        + response[content..]
            .find(
                "

",
            )
            .expect("the recorded event ends")
        + 2;
    let (server_address, mut requests) = RecordedProvider::build_llama()
        .with_partial_response(response, std::iter::once(0..end))
        .with_response(response)
        .start_paused()
        .await;
    let application_home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(application_home.path())
        .build_configuration(serde_json::json!({
            "default_provider": "llama",
            "providers": {
                "llama": {
                    "address": server_address,
                    "default_model": "LFM3-Omni-2B-Q4_K_M",
                    "models": [
                        {
                            "name": "LFM3-Omni-2B-Q4_K_M"
                        },
                        {
                            "name": "MiniCPM5-2B-Q4_K_M"
                        }
                    ]
                }
            }
        }))
        .write()
        .expect("the application snapshot can be written");
    let mut application = build_test_app(application_home.path()).run();
    application
        .wait_for_screen(|screen| read_bottom_line(screen).contains("LFM3-Omni-2B-Q4_K_M"))
        .await;

    application.send_message(ASTEROIDS_PLAN_PROMPT);
    let mut first_request = receive_request_or_error(&mut requests, &mut application).await;
    crate::features::support::send_response(&mut first_request).await;
    application
        .wait_for_screen(|screen| {
            (0..screen.area.height - 4).any(|row| {
                let line = (0..screen.area.width)
                    .map(|column| screen[(column, row)].symbol())
                    .collect::<String>();
                line.trim() == "##"
            })
        })
        .await;

    application.press_key(KeyCode::Esc);
    let screen = application
        .wait_for_screen(|screen| read_history(screen).contains("Request was aborted"))
        .await;
    let notice_row = (1..screen.area.height - 4)
        .find(|&row| {
            let line = (0..screen.area.width)
                .map(|column| screen[(column, row)].symbol())
                .collect::<String>();
            line.trim() == "Request was aborted"
        })
        .expect("the abort notice is visible");
    let partial_response = (0..screen.area.width)
        .map(|column| screen[(column, notice_row - 1)].symbol())
        .collect::<String>();
    assert_eq!(partial_response.trim(), "##");
    for column in 0.."Request was aborted".len() {
        let column = u16::try_from(column).expect("the notice fits in the terminal");
        assert_eq!(screen[(column, notice_row)].fg, Color::Rgb(200, 78, 78));
    }
    wait_for_response_disconnect(&first_request).await;

    application.send_message("Continue");
    let mut second_request = receive_request_or_error(&mut requests, &mut application).await;
    assert_received_messages(
        &second_request,
        &[
            ("system", &super::support::get_working_directory_message()),
            ("user", ASTEROIDS_PLAN_PROMPT),
            ("user", "Continue"),
        ],
    );
    crate::features::support::send_response(&mut second_request).await;
    application
        .wait_for_screen(|screen| {
            read_screen(screen).contains("restart the game.")
                && read_bottom_line(screen).contains('⌛')
        })
        .await;
}

#[tokio::test]
async fn user_sees_failed_request() {
    let response = include_str!(
        "fixtures/llama/start_session_and_scroll_through_long_response/0001.response.txt"
    );
    let content = response
        .find("\"delta\":\"##")
        .expect("the recorded response starts its content");
    let end = content
        + response[content..]
            .find(
                "

",
            )
            .expect("the recorded event ends")
        + 2;
    let (server_address, mut requests) = RecordedProvider::build_llama()
        .with_partial_response(response, std::iter::once(0..end))
        .with_response(response)
        .start_paused()
        .await;
    let application_home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(application_home.path())
        .build_configuration(serde_json::json!({
            "default_provider": "llama",
            "providers": {
                "llama": {
                    "address": server_address,
                    "default_model": "LFM3-Omni-2B-Q4_K_M",
                    "models": [
                        {
                            "name": "LFM3-Omni-2B-Q4_K_M"
                        },
                        {
                            "name": "MiniCPM5-2B-Q4_K_M"
                        }
                    ]
                }
            }
        }))
        .write()
        .expect("the application snapshot can be written");
    let mut application = build_test_app(application_home.path()).run();
    application
        .wait_for_screen(|screen| read_bottom_line(screen).contains("LFM3-Omni-2B-Q4_K_M"))
        .await;
    application.send_message(ASTEROIDS_PLAN_PROMPT);
    let mut first_request = receive_request_or_error(&mut requests, &mut application).await;
    crate::features::support::send_response(&mut first_request).await;
    application
        .wait_for_screen(|screen| read_history(screen).contains("##"))
        .await;
    drop(first_request);
    application
        .wait_for_screen(|screen| read_history(screen).contains("Request failed"))
        .await;
    application.send_message("Continue");
    let mut second_request = receive_request(&mut requests).await;
    assert_received_messages(
        &second_request,
        &[
            ("system", &super::support::get_working_directory_message()),
            ("user", ASTEROIDS_PLAN_PROMPT),
            ("user", "Continue"),
        ],
    );
    crate::features::support::send_response(&mut second_request).await;
    application
        .wait_for_screen(|screen| {
            read_screen(screen).contains("restart the game.")
                && read_bottom_line(screen).contains('⌛')
        })
        .await;
}

#[tokio::test]
async fn user_aborts_response_after_completed_tool() {
    let workspace = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/features/fixtures/assets/workspace/project"
    );
    let response = include_str!("fixtures/openai/chat.txt");
    let end = response
        .find("event: response.output_text.done")
        .expect("the response has streamed text");
    let (address, mut requests) = RecordedProvider::build_openai()
        .with_response(include_str!("fixtures/openai/tool-call.txt"))
        .with_partial_response(response, std::iter::once(0..end))
        .with_response(include_str!("fixtures/openai/continuation.txt"))
        .start_paused()
        .await;
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_openai(&address)
        .write()
        .expect("the application snapshot can be written");
    let mut application = build_test_app(home.path())
        .with_arguments(&["--working-directory", workspace, "--tools", "read"])
        .build_clipboard_command(vec!["true".to_owned()])
        .run();
    application.send_message("Read the greeting file");
    let mut request = receive_request(&mut requests).await;
    super::support::send_response(&mut request).await;
    let mut request = receive_request(&mut requests).await;
    application.click_read("greeting.txt").await;
    super::support::send_response(&mut request).await;
    application
        .wait_for_screen(|screen| read_history(screen).contains("Hello, world!"))
        .await;
    application.press_key(KeyCode::Esc);
    let screen = application
        .wait_for_screen(|screen| read_history(screen).contains("Request was aborted"))
        .await;
    let history = read_history(&screen);
    assert!(history.contains("greeting.txt"));
    assert!(history.contains("Hello, Shodan!"));
    assert!(history.contains("Hello, world!"));
    application.send_message("Continue");
    let mut request = receive_request(&mut requests).await;
    let input = request.body["input"]
        .as_array()
        .expect("the conversation input is an array");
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
    assert!(!request.body["input"].to_string().contains("Hello, world!"));
    super::support::send_response(&mut request).await;
    application
        .wait_for_screen(|screen| read_bottom_line(screen).contains('⌛'))
        .await;
}

#[tokio::test]
async fn user_aborts_tool_call_response() {
    let workspace = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/features/fixtures/assets/workspace/project"
    );
    let response = include_str!("fixtures/llama/list_directory/0001.response.txt");
    let call_start = response
        .find("event: response.function_call_arguments.delta")
        .expect("the recorded response contains a tool call");
    let call_end = response[call_start..]
        .find("\n\n")
        .expect("the recorded tool call chunk ends")
        + call_start
        + 2;
    let (server_address, mut requests) = RecordedProvider::build_llama()
        .with_partial_response(response, std::iter::once(0..call_end))
        .with_response(include_str!(
            "fixtures/llama/connect_to_configured_server/0001.response.txt"
        ))
        .start_paused()
        .await;
    let application_home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(application_home.path())
        .build_configuration(serde_json::json!({
            "default_provider": "llama",
            "providers": {
                "llama": {
                    "address": server_address,
                    "default_model": "inkling2-code",
                    "models": [
                        {
                            "name": "inkling2-code",
                            "thinking_level": "low"
                        },
                        {
                            "name": "Qwen3.8-27B-UD-IQ4_XS",
                            "thinking_level": "low",
                            "hotkey": "ctrl+1"
                        }
                    ]
                }
            }
        }))
        .write()
        .expect("the application snapshot can be written");
    let mut application = build_test_app(application_home.path())
        .with_arguments(&["--working-directory", workspace])
        .run();
    application
        .wait_for_screen(|screen| read_bottom_line(screen).contains("inkling2-code"))
        .await;
    application.press_control_key('1');
    application
        .wait_for_screen(|screen| read_bottom_line(screen).contains("Qwen3.8-27B-UD-IQ4_XS"))
        .await;
    let prompt = "List all entries in ., including hidden entries, using the ls tool. Show the exact listing.";
    application.send_message(prompt);
    let mut first_request = receive_request_or_error(&mut requests, &mut application).await;

    super::support::send_response(&mut first_request).await;
    application.press_key(KeyCode::Esc);
    application
        .wait_for_screen(|screen| read_history(screen).contains("Request was aborted"))
        .await;
    wait_for_response_disconnect(&first_request).await;
    let next_prompt = "Ignore the previous request. Say hello.";
    application.send_message(next_prompt);
    let mut second_request = receive_request_or_error(&mut requests, &mut application).await;
    assert_received_messages(
        &second_request,
        &[
            ("system", &format!("Current working directory: {workspace}")),
            ("user", prompt),
            ("user", next_prompt),
        ],
    );
    super::support::send_response(&mut second_request).await;
    application
        .wait_for_screen(|screen| read_screen(screen).contains("Hello"))
        .await;
}

#[tokio::test]
async fn user_watches_model_thinking() {
    let workspace = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/features/fixtures/assets/workspace/project"
    );
    let response = include_str!("fixtures/llama/read_file/0001.response.txt");
    let thinking_end = response
        .find("\"delta\":\" wants\"")
        .expect("the recorded response contains the model's thinking");
    let thinking_end = thinking_end
        + response[thinking_end..]
            .find("\n\n")
            .expect("the recorded thinking chunk ends")
        + 2;
    let (server_address, mut requests) = RecordedProvider::build_llama()
        .with_partial_response(response, [0..thinking_end, thinking_end..response.len()])
        .with_response(include_str!("fixtures/llama/read_file/0002.response.txt"))
        .start_paused()
        .await;
    let application_home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(application_home.path())
        .build_configuration(serde_json::json!({
            "default_provider": "llama",
            "providers": {
                "llama": {
                    "address": server_address,
                    "default_model": "inkling2-code",
                    "models": [
                        {
                            "name": "inkling2-code",
                            "thinking_level": "low"
                        },
                        {
                            "name": "Qwen3.8-27B-UD-IQ4_XS",
                            "thinking_level": "low",
                            "hotkey": "ctrl+1"
                        }
                    ]
                }
            }
        }))
        .write()
        .expect("the application snapshot can be written");
    let mut application = build_test_app(application_home.path())
        .with_arguments(&["--working-directory", workspace])
        .run();
    application
        .wait_for_screen(|screen| read_bottom_line(screen).contains("inkling2-code"))
        .await;
    application.press_control_key('1');
    application
        .wait_for_screen(|screen| read_bottom_line(screen).contains("Qwen3.8-27B-UD-IQ4_XS"))
        .await;
    application.send_message("Read greeting.txt using the read tool and show its exact contents.");
    let mut first_request = receive_request_or_error(&mut requests, &mut application).await;

    super::support::send_response(&mut first_request).await;
    let screen = application
        .wait_for_screen(|screen| read_history(screen).contains("The user wants"))
        .await;
    for text in ["The user wants"] {
        let row = (0..screen.area.height - 4)
            .find(|&row| {
                let line = (0..screen.area.width)
                    .map(|column| screen[(column, row)].symbol())
                    .collect::<String>();
                line.starts_with(text)
            })
            .expect("the thinking is visible");
        let preceding_line = (0..screen.area.width)
            .map(|column| screen[(column, row - 1)].symbol())
            .collect::<String>();
        assert_eq!(preceding_line.trim(), "");
        assert_eq!(screen[(0, row - 2)].bg, Color::Rgb(38, 34, 41));
        let earlier_line = (0..screen.area.width)
            .map(|column| screen[(column, row - 3)].symbol())
            .collect::<String>();
        assert_ne!(earlier_line.trim(), "");
        for column in 0..text.len() {
            let column = u16::try_from(column).expect("the thinking fits in the terminal");
            assert_eq!(screen[(column, row)].fg, Color::Rgb(94, 107, 133));
        }
    }
    super::support::send_response(&mut first_request).await;
    let mut second_request = receive_request_or_error(&mut requests, &mut application).await;
    super::support::send_response(&mut second_request).await;
    application
        .wait_for_screen(|screen| read_history(screen).contains("Hello, Shodan!"))
        .await;
}

#[tokio::test]
async fn user_selects_visible_text() {
    let (server_address, _requests) = RecordedProvider::build_llama()
        .with_response(include_str!(
            "fixtures/llama/start_session_and_scroll_through_long_response/0001.response.txt"
        ))
        .start()
        .await;
    let application_home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(application_home.path())
        .build_configuration(serde_json::json!({
            "default_provider": "llama",
            "providers": {
                "llama": {
                    "address": server_address,
                    "default_model": "LFM3-Omni-2B-Q4_K_M",
                    "models": [
                        {
                            "name": "LFM3-Omni-2B-Q4_K_M"
                        },
                        {
                            "name": "MiniCPM5-2B-Q4_K_M"
                        }
                    ]
                }
            }
        }))
        .write()
        .expect("the application snapshot can be written");
    let mut application = build_test_app(application_home.path())
        .build_clipboard_command(vec!["true".to_owned()])
        .run();
    application
        .wait_for_screen(|screen| read_bottom_line(screen).contains("LFM3-Omni-2B-Q4_K_M"))
        .await;
    application.send_message(ASTEROIDS_PLAN_PROMPT);
    application
        .wait_for_screen(|screen| {
            read_history(screen).contains("restart the game.")
                && read_bottom_line(screen).contains('⌛')
        })
        .await;
    application.enter_text("message");
    application
        .wait_for_screen(|screen| read_screen(screen).contains("message"))
        .await;

    application.scroll_mouse(MouseEventKind::Down(MouseButton::Left), 2, 0);
    application.scroll_mouse(MouseEventKind::Drag(MouseButton::Left), 5, 11);
    application.scroll_mouse(MouseEventKind::Up(MouseButton::Left), 5, 11);
    application
        .wait_for_screen(|screen| {
            [(2, 0), (0, 3), (0, 4), (0, 5)].iter().all(|position| {
                screen[*position].bg == Color::Rgb(213, 170, 42)
                    && screen[*position].fg == Color::Rgb(27, 22, 31)
            }) && screen[(0, 2)].bg != Color::Rgb(213, 170, 42)
        })
        .await;

    application.scroll_mouse(MouseEventKind::Down(MouseButton::Left), 7, 9);
    application.scroll_mouse(MouseEventKind::Drag(MouseButton::Left), 1, 9);
    application.scroll_mouse(MouseEventKind::Up(MouseButton::Left), 1, 9);
    application
        .wait_for_screen(|screen| {
            screen[(1, 9)].bg == Color::Rgb(213, 170, 42)
                && screen[(7, 9)].bg == Color::Rgb(213, 170, 42)
                && screen[(2, 0)].bg == Color::Rgb(27, 22, 31)
        })
        .await;
}

#[tokio::test]
async fn user_scrolls_with_conversation_selection() {
    let (server_address, _requests) = RecordedProvider::build_llama()
        .with_response(include_str!(
            "fixtures/llama/start_session_and_scroll_through_long_response/0001.response.txt"
        ))
        .start()
        .await;
    let application_home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(application_home.path())
        .build_configuration(serde_json::json!({
            "default_provider": "llama",
            "providers": {
                "llama": {
                    "address": server_address,
                    "default_model": "LFM3-Omni-2B-Q4_K_M",
                    "models": [
                        {
                            "name": "LFM3-Omni-2B-Q4_K_M"
                        },
                        {
                            "name": "MiniCPM5-2B-Q4_K_M"
                        }
                    ]
                }
            }
        }))
        .write()
        .expect("the application snapshot can be written");
    let mut application = build_test_app(application_home.path())
        .build_clipboard_command(vec!["true".to_owned()])
        .run();
    application
        .wait_for_screen(|screen| read_bottom_line(screen).contains("LFM3-Omni-2B-Q4_K_M"))
        .await;
    application.send_message(ASTEROIDS_PLAN_PROMPT);
    let screen = application
        .wait_for_screen(|screen| {
            read_history(screen).contains("restart the game.")
                && read_bottom_line(screen).contains('⌛')
        })
        .await;
    let original_history = read_history(&screen);
    application.scroll_mouse(MouseEventKind::Down(MouseButton::Left), 0, 3);
    application.scroll_mouse(MouseEventKind::Drag(MouseButton::Left), 4, 3);
    application.scroll_mouse(MouseEventKind::Up(MouseButton::Left), 4, 3);
    application
        .wait_for_screen(|screen| screen[(0, 3)].bg == Color::Rgb(213, 170, 42))
        .await;
    application.scroll_mouse(MouseEventKind::ScrollUp, 0, 9);
    application
        .wait_for_screen(|screen| read_history(screen) != original_history)
        .await;
    application.scroll_mouse(MouseEventKind::ScrollDown, 0, 9);
    application
        .wait_for_screen(|screen| {
            read_history(screen) == original_history
                && screen[(0, 3)].bg == Color::Rgb(213, 170, 42)
                && screen[(4, 3)].bg == Color::Rgb(213, 170, 42)
        })
        .await;
}

#[tokio::test]
async fn user_extends_selection_beyond_visible_conversation() {
    let (server_address, _requests) = RecordedProvider::build_llama()
        .with_response(include_str!(
            "fixtures/llama/start_session_and_scroll_through_long_response/0001.response.txt"
        ))
        .start()
        .await;
    let application_home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(application_home.path())
        .build_configuration(serde_json::json!({
            "default_provider": "llama",
            "providers": {
                "llama": {
                    "address": server_address,
                    "default_model": "LFM3-Omni-2B-Q4_K_M",
                    "models": [
                        {
                            "name": "LFM3-Omni-2B-Q4_K_M"
                        },
                        {
                            "name": "MiniCPM5-2B-Q4_K_M"
                        }
                    ]
                }
            }
        }))
        .write()
        .expect("the application snapshot can be written");
    let mut application = build_test_app(application_home.path())
        .build_clipboard_command(vec!["true".to_owned()])
        .run();
    application
        .wait_for_screen(|screen| read_bottom_line(screen).contains("LFM3-Omni-2B-Q4_K_M"))
        .await;
    application.send_message(ASTEROIDS_PLAN_PROMPT);
    let screen = application
        .wait_for_screen(|screen| {
            read_history(screen).contains("restart the game.")
                && read_bottom_line(screen).contains('⌛')
        })
        .await;
    let original_history = read_history(&screen);
    application.scroll_mouse(MouseEventKind::Down(MouseButton::Left), 2, 3);
    application.scroll_mouse(MouseEventKind::Drag(MouseButton::Left), 2, 0);
    application
        .wait_for_screen(|screen| {
            read_history(screen) != original_history
                && screen[(2, 0)].bg == Color::Rgb(213, 170, 42)
        })
        .await;
    application.scroll_mouse(MouseEventKind::Up(MouseButton::Left), 2, 0);
}

#[tokio::test]
async fn user_scrolls_conversation_history_with_mouse_wheel() {
    let (server_address, _requests) = RecordedProvider::build_llama()
        .with_response(include_str!(
            "fixtures/llama/start_session_and_scroll_through_long_response/0001.response.txt"
        ))
        .start()
        .await;
    let application_home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(application_home.path())
        .build_configuration(serde_json::json!({
            "default_provider": "llama",
            "providers": {
                "llama": {
                    "address": server_address,
                    "default_model": "LFM3-Omni-2B-Q4_K_M",
                    "models": [
                        {
                            "name": "LFM3-Omni-2B-Q4_K_M"
                        },
                        {
                            "name": "MiniCPM5-2B-Q4_K_M"
                        }
                    ]
                }
            }
        }))
        .write()
        .expect("the application snapshot can be written");
    let mut application = build_test_app(application_home.path())
        .build_clipboard_command(vec!["true".to_owned()])
        .run();
    application
        .wait_for_screen(|screen| read_bottom_line(screen).contains("LFM3-Omni-2B-Q4_K_M"))
        .await;
    application.send_message(ASTEROIDS_PLAN_PROMPT);
    let bottom_screen = application
        .wait_for_screen(|screen| {
            read_screen(screen).contains("restart the game.")
                && read_bottom_line(screen).contains('⌛')
        })
        .await;
    let bottom_history = read_history(&bottom_screen);

    application.scroll_mouse(MouseEventKind::ScrollUp, 0, 9);
    let earlier_screen = application
        .wait_for_screen(|screen| read_history(screen) != bottom_history)
        .await;
    let earlier_history = read_history(&earlier_screen);
    let width = usize::from(earlier_screen.area.width);
    let scroll_lines = 3;
    let scroll_offset = width * scroll_lines;
    let earlier_lines = earlier_history
        .chars()
        .skip(scroll_offset)
        .collect::<String>();
    let bottom_lines = bottom_history
        .chars()
        .take(earlier_lines.chars().count())
        .collect::<String>();
    assert_eq!(earlier_lines, bottom_lines);

    application.scroll_mouse(MouseEventKind::ScrollDown, 0, 11);
    application
        .wait_for_screen(|screen| read_history(screen) == bottom_history)
        .await;
}

#[tokio::test]
async fn user_composes_message() {
    let (server_address, _requests) = RecordedProvider::build_llama()
        .with_response(include_str!(
            "fixtures/llama/watch_model_thinking/0001.response.txt"
        ))
        .start_paused()
        .await;
    let application_home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(application_home.path())
        .build_configuration(serde_json::json!({
            "default_provider": "llama",
            "providers": {
                "llama": {
                    "address": server_address,
                    "default_model": "LFM3-Omni-2B-Q4_K_M",
                    "models": [
                        {
                            "name": "LFM3-Omni-2B-Q4_K_M"
                        },
                        {
                            "name": "MiniCPM5-2B-Q4_K_M"
                        }
                    ]
                }
            }
        }))
        .write()
        .expect("the application snapshot can be written");
    let mut application = build_test_app(application_home.path()).run();
    application
        .wait_for_screen(|screen| read_bottom_line(screen).contains("LFM3-Omni-2B-Q4_K_M"))
        .await;
    application.enter_text("Hello");
    let screen = application
        .wait_for_screen(|screen| read_screen(screen).contains("Hello"))
        .await;
    for row in [screen.area.height - 4, screen.area.height - 2] {
        for column in 1..screen.area.width - 1 {
            let cell = &screen[(column, row)];
            assert_eq!(cell.symbol(), "─");
            assert_eq!(cell.fg, Color::Rgb(94, 107, 133));
        }
    }
    application.press_key(KeyCode::Enter);
    let screen = application
        .wait_for_screen(|screen| read_history(screen).contains("Hello"))
        .await;
    let row = (0..screen.area.height - 4)
        .find(|&row| screen[(0, row)].symbol() == "H")
        .expect("the user message is visible");
    for column in 0..screen.area.width {
        for message_row in row - 1..=row + 1 {
            assert_eq!(screen[(column, message_row)].bg, Color::Rgb(38, 34, 41));
            if message_row != row {
                assert_eq!(screen[(column, message_row)].symbol(), " ");
            }
        }
    }
}

#[tokio::test]
async fn user_exits_with_ctrl_c() {
    let home = tempfile::tempdir().expect("the test home can be created");
    let mut application = build_test_app(home.path()).run();
    application.stop().await;
}

#[tokio::test]
async fn user_jumps_to_beginning_and_end_of_conversation() {
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_openai("http://127.0.0.1:1")
        .build_file(
            super::support::get_project_session_path("26-01-01_00-00-00-000.jsonl"),
            include_str!("fixtures/tui/long_conversation/session.jsonl"),
        )
        .write()
        .expect("the application snapshot can be written");
    let mut application = build_test_app(home.path())
        .with_arguments(&["--session", "0"])
        .run();
    application
        .wait_for_screen(|screen| read_history(screen).contains("read src/tools/mcp.rs"))
        .await;
    application.press_control_home();
    application
        .wait_for_screen(|screen| read_history(screen).contains("Research relevant source code"))
        .await;
    application.press_control_end();
    application
        .wait_for_screen(|screen| read_history(screen).contains("read src/tools/mcp.rs"))
        .await;
}

#[tokio::test]
async fn user_starts_session_and_scrolls_through_long_response() {
    let response = include_str!(
        "fixtures/llama/start_session_and_scroll_through_long_response/0001.response.txt"
    );
    let content = response
        .find("\"delta\":\"##")
        .expect("the recorded response starts its content");
    let end = content
        + response[content..]
            .find(
                "

",
            )
            .expect("the recorded event ends")
        + 2;
    let (server_address, mut requests) = RecordedProvider::build_llama()
        .with_partial_response(response, [0..end, end..response.len()])
        .start_paused()
        .await;
    let application_home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(application_home.path())
        .build_configuration(serde_json::json!({
            "default_provider": "llama",
            "providers": {
                "llama": {
                    "address": server_address,
                    "default_model": "LFM3-Omni-2B-Q4_K_M",
                    "models": [
                        {
                            "name": "LFM3-Omni-2B-Q4_K_M"
                        },
                        {
                            "name": "MiniCPM5-2B-Q4_K_M"
                        }
                    ]
                }
            }
        }))
        .write()
        .expect("the application snapshot can be written");
    let mut application = build_test_app(application_home.path()).run();

    application
        .wait_for_screen(|screen| read_bottom_line(screen).contains("LFM3-Omni-2B-Q4_K_M"))
        .await;
    application.send_message(ASTEROIDS_PLAN_PROMPT);
    let mut request = receive_request_or_error(&mut requests, &mut application).await;
    assert_received_messages(
        &request,
        &[
            ("system", &super::support::get_working_directory_message()),
            ("user", ASTEROIDS_PLAN_PROMPT),
        ],
    );
    let before_response = application
        .wait_for_screen(|screen| {
            read_history(screen).contains("Write a proof-of-concept plan")
                && screen.content().iter().any(|cell| {
                    cell.symbol() == "W" && cell.bg == ratatui::style::Color::Rgb(38, 34, 41)
                })
        })
        .await;
    crate::features::support::send_response(&mut request).await;
    let screen = application
        .wait_for_screen(|screen| read_history(screen) != read_history(&before_response))
        .await;
    let history = read_history(&screen);
    assert!(history.contains("##"));
    crate::features::support::send_response(&mut request).await;
    application
        .wait_for_screen(|screen| {
            read_screen(screen).contains("restart the game.")
                && read_bottom_line(screen).contains('⌛')
        })
        .await;

    for _ in 0..100 {
        application.press_key(KeyCode::PageUp);
    }
    let earlier_history = application
        .wait_for_screen(|screen| {
            let contents = read_screen(screen);
            contents.contains("Write a proof-of-concept plan")
        })
        .await;
    application.press_key(KeyCode::PageDown);
    application
        .wait_for_screen(|screen| read_history(screen) != read_history(&earlier_history))
        .await;
    for _ in 0..100 {
        application.press_key(KeyCode::PageDown);
    }
    application
        .wait_for_screen(|screen| {
            read_screen(screen).contains("restart the game.")
                && read_bottom_line(screen).contains('⌛')
        })
        .await;
}

#[tokio::test]
async fn user_runs_concurrent_tools() {
    let _commands = CONCURRENT_COMMANDS.lock().await;
    let (address, mut requests) = RecordedProvider::build_llama()
        .with_response(CONCURRENT_TOOLS_RESPONSE)
        .with_response(CONCURRENT_TOOLS_FOLLOWUP)
        .start_paused()
        .await;
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_llama(&address)
        .write()
        .expect("the application snapshot can be written");
    let mut application = build_test_app(home.path())
        .with_arguments(&["--tools", "bash,read,grep"])
        .with_terminal_size(200, 50)
        .run();
    application.send_message("Run both commands, read notes.txt, and search it for Notes.");
    let mut request = receive_request(&mut requests).await;
    send_response(&mut request).await;
    wait_for_tool_process_start("sleep 2; printf first-marker").await;
    wait_for_tool_process_start("sleep 3; printf second-marker").await;
    wait_for_tool_process_start("sleep 2; printf first-marker").await;
    let mut request = receive_request(&mut requests).await;
    let input = request.body["input"]
        .as_array()
        .expect("the request contains the conversation");
    assert_eq!(
        input
            .iter()
            .filter(|item| item["type"] == "function_call_output")
            .count(),
        4
    );
    assert_eq!(get_tool_output(&request, "read"), "Notes\n");
    assert_eq!(get_tool_output(&request, "grep"), "notes.txt:1:Notes");
    for (command, output) in [
        ("sleep 2; printf first-marker", "first-marker"),
        ("sleep 3; printf second-marker", "second-marker"),
    ] {
        let call = input
            .iter()
            .find(|item| {
                item["type"] == "function_call"
                    && item["name"] == "bash"
                    && item["arguments"]
                        .as_str()
                        .is_some_and(|arguments| arguments.contains(command))
            })
            .expect("the model requested the command");
        assert!(
            input
                .iter()
                .any(|item| item["type"] == "function_call_output"
                    && item["call_id"] == call["call_id"]
                    && item["output"] == output)
        );
    }
    application
        .wait_for_screen(|screen| {
            let history = read_history(screen);
            history.contains("project/notes.txt 1-1")
                && history.contains("notes.txt:1:Notes")
                && history.matches("first-marker").count() == 2
                && history.matches("second-marker").count() == 2
        })
        .await;
    send_response(&mut request).await;
    application
        .wait_for_screen(|screen| {
            read_history(screen).contains("All four tool calls completed successfully.")
        })
        .await;
}

#[tokio::test]
async fn user_interrupts_concurrent_tools() {
    let (address, mut requests) = RecordedProvider::build_llama()
        .with_response(include_str!(
            "fixtures/llama/interrupt_concurrent_tools/0001.response.txt"
        ))
        .with_response(include_str!(
            "fixtures/llama/watch_model_thinking/0001.response.txt"
        ))
        .start_paused()
        .await;
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_llama(&address)
        .write()
        .expect("the application snapshot can be written");
    let mut application = build_test_app(home.path())
        .with_arguments(&["--tools", "bash,read,grep"])
        .with_terminal_size(200, 50)
        .run();
    application.send_message("Run both commands, read notes.txt, and search it for Notes.");
    let mut request = receive_request(&mut requests).await;
    send_response(&mut request).await;
    wait_for_tool_process_start("sleep 10; printf first-marker").await;
    wait_for_tool_process_start("sleep 12; printf second-marker").await;
    application
        .wait_for_screen(|screen| {
            let history = read_history(screen);
            history.contains("notes.txt:1:Notes") && history.contains("project/notes.txt 1-1")
        })
        .await;
    application.press_key(KeyCode::Esc);
    let interruption = "The tool call was interrupted. Side effects are unknown.";
    application
        .wait_for_screen(|screen| {
            let history = read_history(screen);
            history.contains("project/notes.txt 1-1") && history.matches(interruption).count() == 2
        })
        .await;
    wait_for_tool_process_death("sleep 10; printf first-marker").await;
    wait_for_tool_process_death("sleep 12; printf second-marker").await;
    application.send_message("Say hello.");
    let mut request = receive_request(&mut requests).await;
    let input = request.body["input"]
        .as_array()
        .expect("the request contains the conversation");
    assert_eq!(get_tool_output(&request, "read"), "Notes\n");
    assert_eq!(get_tool_output(&request, "grep"), "notes.txt:1:Notes");
    let calls = input
        .iter()
        .filter(|item| item["type"] == "function_call" && item["name"] == "bash")
        .collect::<Vec<_>>();
    assert_eq!(calls.len(), 2);
    for call in calls {
        assert!(
            input
                .iter()
                .any(|item| item["type"] == "function_call_output"
                    && item["call_id"] == call["call_id"]
                    && item["output"] == format!("Error: {interruption}"))
        );
    }
    send_response(&mut request).await;
    application
        .wait_for_screen(|screen| read_history(screen).contains("Hello! How can I help you today?"))
        .await;
}

#[tokio::test]
async fn user_receives_concurrent_results_when_tool_fails() {
    let _commands = CONCURRENT_COMMANDS.lock().await;
    let (address, mut requests) = RecordedProvider::build_llama()
        .with_response(CONCURRENT_TOOLS_RESPONSE)
        .with_response(CONCURRENT_TOOLS_FOLLOWUP)
        .start_paused()
        .await;
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_llama(&address)
        .write()
        .expect("the application snapshot can be written");
    let mut application = build_test_app(home.path())
        .with_arguments(&["--tools", "bash,read"])
        .with_terminal_size(200, 50)
        .run();
    application.send_message("Run both commands, read notes.txt, and search it for Notes.");
    let mut request = receive_request(&mut requests).await;
    send_response(&mut request).await;
    let request = receive_request(&mut requests).await;
    let input = request.body["input"]
        .as_array()
        .expect("the request contains the conversation");
    assert_eq!(
        input
            .iter()
            .filter(|item| item["type"] == "function_call_output")
            .count(),
        4
    );
    assert_eq!(get_tool_output(&request, "read"), "Notes\n");
    assert_eq!(
        get_tool_output(&request, "grep"),
        "Error: tool unavailable for selected system prompt"
    );
    for output in ["first-marker", "second-marker"] {
        assert!(
            input
                .iter()
                .any(|item| item["type"] == "function_call_output" && item["output"] == output)
        );
    }
    application
        .wait_for_screen(|screen| {
            let history = read_history(screen);
            history.contains("project/notes.txt 1-1")
                && history.contains("tool unavailable for selected system prompt")
                && history.matches("first-marker").count() == 2
                && history.matches("second-marker").count() == 2
        })
        .await;
}
