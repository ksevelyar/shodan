use super::support::{RecordedProvider, read_bottom_line, read_history, receive_request};
use crate::features::support::{build_app_snapshot, build_test_app};
use crossterm::event::{MouseButton, MouseEventKind};
use ratatui::style::Color;

#[tokio::test]
async fn user_reads_conversation_with_highlighted_messages() {
    let (address, mut requests) = RecordedProvider::build_openai()
        .with_response(include_str!("fixtures/openai/chat.txt"))
        .with_response(include_str!("fixtures/openai/chat.txt"))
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
        .wait_for_screen(|screen| read_history(screen).contains("Hello, world!"))
        .await;
    application.send_message("First line\n\nLast line");
    let mut request = receive_request(&mut requests).await;
    crate::features::support::send_response(&mut request).await;
    let screen = application
        .wait_for_screen(|screen| read_history(screen).matches("Hello, world!").count() == 2)
        .await;
    let row_with = |text: &str| {
        (0..screen.area.height)
            .find(|&row| {
                (0..screen.area.width)
                    .map(|column| screen[(column, row)].symbol())
                    .collect::<String>()
                    .trim()
                    == text
            })
            .expect("the conversation line is visible")
    };
    let model_row = row_with("Hello, world!");
    let user_row = row_with("First line");
    assert_eq!(row_with("Last line"), user_row + 2);
    assert_eq!(model_row + 3, user_row);
    assert_eq!(screen[(0, user_row + 5)].symbol(), "H");
    assert_eq!(screen[(0, user_row + 5)].fg, Color::Rgb(200, 195, 185));
    assert_eq!(screen[(0, model_row)].fg, Color::Rgb(200, 195, 185));
    assert_eq!(screen[(0, user_row)].fg, Color::Rgb(200, 195, 185));
    for column in 0..screen.area.width {
        for row in user_row - 1..=user_row + 3 {
            assert_eq!(screen[(column, row)].bg, Color::Rgb(38, 34, 41));
            if row == user_row - 1 || row == user_row + 3 {
                assert_eq!(screen[(column, row)].symbol(), " ");
            }
        }
        for row in [user_row - 2, user_row + 4] {
            assert_eq!(screen[(column, row)].symbol(), " ");
            assert_eq!(screen[(column, row)].bg, Color::Rgb(27, 22, 31));
        }
    }
}

#[tokio::test]
async fn user_reads_diff_in_model_response() {
    let home = tempfile::tempdir().expect("the test home can be created");
    let session = crate::features::support::get_project_session_path("26-01-01_00-00-00-000.jsonl");
    let messages = [
        serde_json::json!({"system_message": {"timestamp": "2026-01-01T00:00:00Z", "session_identifier": "c2a8871e-1601-4c72-9726-856625934a7a", "system_prompt_name": "blank", "content": "", "tools": [], "mcp_servers": [], "tool_definitions": []}}),
        serde_json::json!({"user_message": {"timestamp": "2026-01-01T00:00:01Z", "content": [{"text": "Show changes"}], "provider": "llama", "model": "inkling2-code"}}),
        serde_json::json!({"response": {
            "timestamp": "2026-01-01T00:00:02Z",
            "content": "Proposed changes:\n\n```diff\n-* old text\n+* new text\n```",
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
        .wait_for_screen(|screen| read_history(screen).contains("+* new text"))
        .await;
    for (text, marker_color, background) in [
        (
            "-* old text",
            Color::Rgb(200, 78, 78),
            Color::Rgb(73, 30, 39),
        ),
        (
            "+* new text",
            Color::Rgb(87, 161, 109),
            Color::Rgb(30, 52, 39),
        ),
    ] {
        let row = (0..screen.area.height)
            .find(|&row| {
                (0..screen.area.width)
                    .map(|column| screen[(column, row)].symbol())
                    .collect::<String>()
                    .starts_with(text)
            })
            .expect("the diff line is visible");
        assert_eq!(screen[(0, row)].fg, marker_color);
        assert_eq!(screen[(1, row)].fg, Color::Rgb(200, 214, 243));
        for column in 0..screen.area.width {
            assert_eq!(screen[(column, row)].bg, background);
        }
    }
}

#[tokio::test]
async fn user_reads_elixir_and_typescript_code() {
    let home = tempfile::tempdir().expect("the test home can be created");
    let session = crate::features::support::get_project_session_path("26-01-01_00-00-00-000.jsonl");
    let messages = [
        serde_json::json!({"system_message": {"timestamp": "2026-01-01T00:00:00Z", "session_identifier": "c2a8871e-1601-4c72-9726-856625934a7a", "system_prompt_name": "blank", "content": "", "tools": [], "mcp_servers": [], "tool_definitions": []}}),
        serde_json::json!({"user_message": {"timestamp": "2026-01-01T00:00:01Z", "content": [{"text": "Show code"}], "provider": "llama", "model": "inkling2-code"}}),
        serde_json::json!({"response": {
            "timestamp": "2026-01-01T00:00:02Z",
            "content": "```elixir\ndefmodule Greeter do\nend\n```\n\n```typescript\nfunction greet(name: string): string {\n  return name;\n}\n```",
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
        .wait_for_screen(|screen| read_history(screen).contains("return name;"))
        .await;
    for text in [
        "defmodule Greeter do",
        "function greet(name: string): string {",
    ] {
        let row = (0..screen.area.height)
            .find(|&row| {
                (0..screen.area.width)
                    .map(|column| screen[(column, row)].symbol())
                    .collect::<String>()
                    .starts_with(text)
            })
            .expect("the code line is visible");
        assert_eq!(screen[(0, row)].fg, Color::Rgb(200, 78, 78));
    }
}

#[tokio::test]
async fn user_composes_message() {
    let application_home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(application_home.path())
        .build_configuration(serde_json::json!({
        "default_provider": "llama",
        "providers": {"llama": {"address": "http://127.0.0.1:8080", "default_model": "model", "models": [{"name": "model"}]}}
    }))
        .write()
        .expect("the application snapshot can be written");
    let mut application = build_test_app(application_home.path())
        .build_clipboard_command(vec!["true".to_owned()])
        .run();
    let screen = application
        .wait_for_screen(|screen| read_bottom_line(screen).contains("llama model"))
        .await;
    assert_eq!(screen[(0, 0)].fg, Color::Rgb(94, 107, 133));
    assert_eq!(screen[(3, 0)].fg, Color::Rgb(129, 124, 134));
    assert_eq!(screen[(0, 0)].bg, Color::Rgb(27, 22, 31));
    assert_eq!(
        screen[(0, screen.area.height - 1)].fg,
        Color::Rgb(129, 124, 134)
    );
    assert_eq!(
        screen[(0, screen.area.height - 1)].bg,
        Color::Rgb(27, 22, 31)
    );
    assert_eq!(screen[(0, 1)].symbol(), " ");
    assert_eq!(screen[(0, 2)].bg, Color::Rgb(38, 34, 41));
    let bottom_row = screen.area.height - 1;
    application.scroll_mouse(MouseEventKind::Down(MouseButton::Left), 0, bottom_row);
    application.scroll_mouse(MouseEventKind::Drag(MouseButton::Left), 3, bottom_row);
    application.scroll_mouse(MouseEventKind::Up(MouseButton::Left), 3, bottom_row);
    application
        .wait_for_screen(|screen| {
            screen[(0, bottom_row)].bg == Color::Rgb(213, 170, 42)
                && screen[(0, bottom_row)].fg == Color::Rgb(27, 22, 31)
        })
        .await;
    assert_eq!(
        screen[(0, screen.area.height - 4)].fg,
        Color::Rgb(94, 107, 133)
    );
    application.send_message("# Hello\nPlain");
    let screen = application
        .wait_for_screen(|screen| read_history(screen).contains("Hello"))
        .await;
    let heading_cell = screen
        .content()
        .iter()
        .find(|cell| cell.symbol() == "H")
        .expect("the user message heading is visible");
    let body_cell = screen
        .content()
        .iter()
        .find(|cell| cell.symbol() == "P")
        .expect("the user message body is visible");
    assert_eq!(heading_cell.bg, Color::Rgb(38, 34, 41));
    assert_eq!(heading_cell.fg, Color::Rgb(213, 170, 42));
    assert_eq!(body_cell.fg, Color::Rgb(200, 195, 185));
}
