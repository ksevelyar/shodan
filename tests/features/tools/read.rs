use crate::features::support::{build_app_snapshot, build_test_app};
use crossterm::event::{MouseButton, MouseEventKind};

use super::{
    super::support::{
        RecordedProvider, read_bottom_line, read_history, read_screen, receive_request,
        receive_request_or_error, send_response_bytes,
    },
    super::support::{read_tool_history, send_scenario_response},
};

fn get_last_read_result(request: &super::super::support::CapturedRequest) -> &str {
    request.body["input"]
        .as_array()
        .expect("the input is an array")
        .iter()
        .rev()
        .find(|item| item["type"] == "function_call_output")
        .expect("the model receives a tool result")["output"]
        .as_str()
        .expect("the result is text")
}

fn assert_read_tool_colors(screen: &ratatui::buffer::Buffer) {
    let history = read_tool_history(screen);
    let (row, line) = history
        .lines()
        .enumerate()
        .find(|(_, line)| {
            line.contains("read tests/features/fixtures/tools/user_reads_part_of_file/lines.txt")
        })
        .expect("the read tool call is visible");
    let column = u16::try_from(line.find("read").expect("the tool name is visible"))
        .expect("the tool name fits in the terminal width");
    let row = u16::try_from(row).expect("the tool call fits in the terminal height");
    assert_eq!(
        screen[(column, row)].fg,
        ratatui::style::Color::Rgb(202, 169, 250)
    );
    assert_eq!(
        screen[(column + 5, row)].fg,
        ratatui::style::Color::Rgb(200, 214, 243)
    );
}

#[tokio::test]
async fn user_continues_reading_large_file() {
    let path = std::path::Path::new("target/read-recordings/large.txt");
    std::fs::create_dir_all(path.parent().expect("the path has a parent"))
        .expect("the directory can be created");
    let content = "hello\n".repeat(1002);
    std::fs::write(path, &content).expect("the file can be written");
    let (address, mut requests) = RecordedProvider::new().start_openai().await;
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_openai(&address)
        .write()
        .expect("the application snapshot can be written");
    let mut application = build_test_app(home.path())
        .with_arguments(&["--tools", "read"])
        .run();
    application.send_message("Read the entire large file.");
    let request = receive_request(&mut requests).await;
    send_response_bytes(
        &request,
        include_str!(
            "../fixtures/continue_reading_large_file/openai/v1-responses/0001.response.txt"
        ),
    )
    .await;
    let request = receive_request(&mut requests).await;
    let first_result = get_last_read_result(&request).to_owned();
    assert!(first_result.contains("Use offset=1001"));
    assert_eq!(first_result.matches("hello\n").count(), 1000);
    send_response_bytes(
        &request,
        include_str!(
            "../fixtures/continue_reading_large_file/openai/v1-responses/0002.response.txt"
        ),
    )
    .await;
    let request = receive_request(&mut requests).await;
    assert_eq!(get_last_read_result(&request), "hello\nhello\n");
    application
        .wait_for_screen(|screen| {
            read_tool_history(screen).contains("read target/read-recordings/large.txt 1001-1002")
        })
        .await;
    std::fs::remove_file(path).expect("the file can be removed");
}

#[tokio::test]
async fn user_continues_reading_long_line() {
    let path = std::path::Path::new("target/read-recordings/long.txt");
    std::fs::create_dir_all(path.parent().expect("the path has a parent"))
        .expect("the directory can be created");
    let content = format!("{}\n", "é".repeat(11000));
    std::fs::write(path, &content).expect("the file can be written");
    let (address, mut requests) = RecordedProvider::new().start_openai().await;
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_openai(&address)
        .write()
        .expect("the application snapshot can be written");
    let application = build_test_app(home.path())
        .with_arguments(&["--tools", "read"])
        .run();
    application.send_message("Read the entire long line.");
    let request = receive_request(&mut requests).await;
    send_response_bytes(
        &request,
        include_str!(
            "../fixtures/continue_reading_long_line/openai/v1-responses/0001.response.txt"
        ),
    )
    .await;
    let request = receive_request(&mut requests).await;
    let first_result = get_last_read_result(&request).to_owned();
    let (first_part, instruction) = first_result
        .split_once("\n[Line 1 continues.")
        .expect("the result includes continuation instructions");
    assert!(instruction.contains("byteOffset=20480"));
    assert_eq!(first_part.len(), 20480);
    send_response_bytes(
        &request,
        include_str!(
            "../fixtures/continue_reading_long_line/openai/v1-responses/0002.response.txt"
        ),
    )
    .await;
    let request = receive_request(&mut requests).await;
    let second_part = get_last_read_result(&request);
    assert_eq!(format!("{first_part}{second_part}"), content);
    std::fs::remove_file(path).expect("the file can be removed");
}

fn assert_file_result_is_visible(screen: &ratatui::buffer::Buffer, tool_path: &str) {
    assert!(read_history(screen).contains("1  Hello, Shodan!"));
    let row = (0..screen.area.height)
        .find(|row| {
            (0..screen.area.width)
                .map(|column| screen[(column, *row)].symbol())
                .collect::<String>()
                .contains("1  Hello, Shodan!")
        })
        .expect("the file contents are visible");
    let preceding_line = (0..screen.area.width)
        .map(|column| screen[(column, row - 1)].symbol())
        .collect::<String>();
    assert_eq!(preceding_line.trim(), "");
    let call_line = (0..screen.area.width)
        .map(|column| screen[(column, row - 2)].symbol())
        .collect::<String>();
    assert_eq!(call_line.trim(), format!("read {tool_path} 1-1"));
    for message_row in row - 3..=row + 1 {
        for column in 0..screen.area.width {
            assert_eq!(
                screen[(column, message_row)].bg,
                ratatui::style::Color::Rgb(38, 34, 41)
            );
            if message_row == row - 3 || message_row == row + 1 {
                assert_eq!(screen[(column, message_row)].symbol(), " ");
            }
        }
    }
}

async fn select_read_result(application: &mut super::super::support::TestApplication, row: u16) {
    application.scroll_mouse(MouseEventKind::Down(MouseButton::Left), 3, row);
    application.scroll_mouse(MouseEventKind::Drag(MouseButton::Left), 7, row);
    application.scroll_mouse(MouseEventKind::Up(MouseButton::Left), 7, row);
    application
        .wait_for_screen(|screen| {
            screen[(3, row)].bg == ratatui::style::Color::Rgb(213, 170, 42)
                && read_tool_history(screen).contains("1  Hello, Shodan!")
        })
        .await;
}

#[tokio::test]
async fn user_reads_file() {
    let (address, mut requests) = RecordedProvider::new().start().await;
    let application_home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(application_home.path())
        .build_configuration(
            serde_json::json!({"default_provider":"llama", "providers": {"llama": {
                "address": address, "default_model": "Inkling-2-Mini-UD-IQ3_XXS", "models": [
                    {"name":"Inkling-2-Mini-UD-IQ3_XXS", "thinking_level":"low"},
                    {"name":"Qwen3.8-27B-UD-IQ4_XS", "thinking_level":"low"}
                ]
            }}}),
        )
        .write()
        .expect("the application snapshot can be written");
    let mut application = build_test_app(application_home.path())
        .with_arguments(&["--tools", "read"])
        .build_clipboard_command(vec!["true".to_owned()])
        .run();
    application
        .wait_for_screen(|screen| read_bottom_line(screen).contains("Inkling-2-Mini-UD-IQ3_XXS"))
        .await;
    application.press_control_key(' ');
    application
        .wait_for_screen(|screen| read_bottom_line(screen).contains("Qwen3.8-27B-UD-IQ4_XS"))
        .await;
    application.send_message("Read tests/features/fixtures/tools/user_reads_file/greeting.txt using the read tool and show its exact contents.");
    let first_request = receive_request_or_error(&mut requests, &mut application).await;
    send_scenario_response(&first_request, "read_file", 1).await;
    let second_request = receive_request_or_error(&mut requests, &mut application).await;
    let messages = second_request.body["messages"]
        .as_array()
        .expect("the conversation is an array");
    let assistant = messages
        .iter()
        .find(|message| message["tool_calls"].is_array())
        .expect("the model requested a tool");
    assert_eq!(assistant["tool_calls"][0]["function"]["name"], "read");
    let arguments = assistant["tool_calls"][0]["function"]["arguments"]
        .as_str()
        .expect("the tool arguments are text");
    let arguments: serde_json::Value =
        serde_json::from_str(arguments).expect("the tool arguments are JSON");
    let expected_arguments =
        serde_json::json!({"path":"tests/features/fixtures/tools/user_reads_file/greeting.txt"});
    assert_eq!(arguments, expected_arguments);
    let calls = assistant["tool_calls"]
        .as_array()
        .expect("the model returned tool calls");
    for call in calls {
        let tool_result = messages
            .iter()
            .find(|message| message["role"] == "tool" && message["tool_call_id"] == call["id"])
            .expect("the conversation contains the result for the tool call");
        let tool_content = tool_result["content"].as_str().expect("the result is text");
        assert!(tool_content.contains("Hello, Shodan!"), "{tool_content}");
    }
    let tool_path = expected_arguments["path"]
        .as_str()
        .expect("the tool path is text");
    let screen = application
        .wait_for_screen(|screen| {
            read_tool_history(screen).contains(&format!("read {tool_path} 1-1"))
        })
        .await;
    assert!(!read_tool_history(&screen).contains("Hello, Shodan!"));
    let row = (0..screen.area.height)
        .find(|&row| {
            (0..screen.area.width)
                .map(|column| screen[(column, row)].symbol())
                .collect::<String>()
                .contains(&format!("read {tool_path} 1-1"))
        })
        .expect("the read request is visible");
    application.scroll_mouse(MouseEventKind::Down(MouseButton::Left), 0, row);
    application.scroll_mouse(MouseEventKind::Drag(MouseButton::Left), 4, row);
    application.scroll_mouse(MouseEventKind::Up(MouseButton::Left), 4, row);
    let screen = application
        .wait_for_screen(|screen| screen[(0, row)].bg == ratatui::style::Color::Rgb(213, 170, 42))
        .await;
    assert!(!read_tool_history(&screen).contains("Hello, Shodan!"));
    application.scroll_mouse(MouseEventKind::Down(MouseButton::Left), 0, row);
    application.scroll_mouse(MouseEventKind::Up(MouseButton::Left), 0, row);
    let screen = application
        .wait_for_screen(|screen| read_tool_history(screen).contains("1  Hello, Shodan!"))
        .await;
    assert_file_result_is_visible(&screen, tool_path);
    let result_row = row + 2;
    select_read_result(&mut application, result_row).await;
    application.scroll_mouse(MouseEventKind::Down(MouseButton::Left), 5, result_row);
    application.scroll_mouse(MouseEventKind::Up(MouseButton::Left), 5, result_row);
    application
        .wait_for_screen(|screen| !read_tool_history(screen).contains("1  Hello, Shodan!"))
        .await;
    send_scenario_response(&second_request, "read_file", 2).await;
    application
        .wait_for_screen(|screen| {
            let screen = read_screen(screen);
            screen.contains("The exact contents") && screen.contains("Hello, Shodan!")
        })
        .await;
}

#[tokio::test]
async fn user_reads_multiple_files() {
    let (address, mut requests) = RecordedProvider::new().start_openai().await;
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_openai(&address)
        .write()
        .expect("the application snapshot can be written");
    let mut application = build_test_app(home.path())
        .with_arguments(&["--tools", "read"])
        .with_terminal_size(120, 1400)
        .run();
    application.send_message("what do you think is biggest tech debt? write plan with all details");
    let request = receive_request(&mut requests).await;
    send_response_bytes(
        &request,
        include_str!(
            "../fixtures/ask_model_to_write_technical_debt_plan/openai/v1-responses/0003.response.txt"
        ),
    )
    .await;
    let _request = receive_request(&mut requests).await;
    let screen = application
        .wait_for_screen(|screen| read_history(screen).contains("read src/events.rs"))
        .await;
    for path in [
        "doc/architecture.md",
        "src/application.rs",
        "src/chats.rs",
        "src/events.rs",
    ] {
        assert!(read_history(&screen).contains(&format!("read {path} 1-")));
    }
    assert!(!read_history(&screen).contains("1  # Architecture"));
    application.click_read("doc/architecture.md").await;
    let screen = application
        .wait_for_screen(|screen| read_history(screen).contains("1  # Architecture"))
        .await;
    assert!(!read_history(&screen).contains("1  use std::{io, time::Duration};"));
    application.click_read("src/events.rs").await;
    application
        .wait_for_screen(|screen| {
            let history = read_history(screen);
            history.contains("1  # Architecture")
                && history.contains("1  use std::{io, time::Duration};")
        })
        .await;
    application.click_read("doc/architecture.md").await;
    application
        .wait_for_screen(|screen| {
            let history = read_history(screen);
            !history.contains("1  # Architecture")
                && history.contains("1  use std::{io, time::Duration};")
        })
        .await;
}

#[tokio::test]
async fn user_reads_part_of_file() {
    let (address, mut requests) = RecordedProvider::new().start().await;
    let application_home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(application_home.path())
        .build_configuration(
            serde_json::json!({"default_provider":"llama", "providers": {"llama": {
                "address": address, "default_model": "Inkling-2-Mini-UD-IQ3_XXS", "models": [
                    {"name":"Inkling-2-Mini-UD-IQ3_XXS", "thinking_level":"low"},
                    {"name":"Qwen3.8-27B-UD-IQ4_XS", "thinking_level":"low"}
                ]
            }}}),
        )
        .write()
        .expect("the application snapshot can be written");
    let mut application = build_test_app(application_home.path())
        .with_arguments(&["--tools", "read"])
        .build_clipboard_command(vec!["true".to_owned()])
        .run();
    application
        .wait_for_screen(|screen| read_bottom_line(screen).contains("Inkling-2-Mini-UD-IQ3_XXS"))
        .await;
    application.press_control_key(' ');
    application
        .wait_for_screen(|screen| read_bottom_line(screen).contains("Qwen3.8-27B-UD-IQ4_XS"))
        .await;
    application.send_message("Read only line 2 of tests/features/fixtures/tools/user_reads_part_of_file/lines.txt using the read tool with offset 2 and limit 1. Show the exact line.");
    let first_request = receive_request_or_error(&mut requests, &mut application).await;
    send_scenario_response(&first_request, "read_part_of_file", 1).await;
    let second_request = receive_request_or_error(&mut requests, &mut application).await;
    let messages = second_request.body["messages"]
        .as_array()
        .expect("the conversation is an array");
    let assistant = messages
        .iter()
        .find(|message| message["tool_calls"].is_array())
        .expect("the model requested a tool");
    assert_eq!(assistant["tool_calls"][0]["function"]["name"], "read");
    let arguments = assistant["tool_calls"][0]["function"]["arguments"]
        .as_str()
        .expect("the tool arguments are text");
    let arguments: serde_json::Value =
        serde_json::from_str(arguments).expect("the tool arguments are JSON");
    let expected_arguments = serde_json::json!({
        "path": "tests/features/fixtures/tools/user_reads_part_of_file/lines.txt",
        "offset": 2,
        "limit": 1
    });
    assert_eq!(arguments, expected_arguments);
    let calls = assistant["tool_calls"]
        .as_array()
        .expect("the model returned tool calls");
    let expected_tool_results: &[&str] = &["Second line"];
    for call in calls {
        let tool_result = messages
            .iter()
            .find(|message| message["role"] == "tool" && message["tool_call_id"] == call["id"])
            .expect("the conversation contains the result for the tool call");
        let tool_content = tool_result["content"].as_str().expect("the result is text");
        for expected in expected_tool_results {
            assert!(tool_content.contains(expected), "{tool_content}");
        }
        assert_eq!(
            tool_content,
            "Second line\n\n[More lines remain. Use offset=3.]"
        );
    }
    let tool_path = expected_arguments["path"]
        .as_str()
        .expect("the tool path is text");
    application.click_read(tool_path).await;
    let screen = application
        .wait_for_screen(|screen| read_tool_history(screen).contains("2  Second line"))
        .await;
    let history = read_tool_history(&screen);
    assert_read_tool_colors(&screen);
    assert!(history.lines().any(|line| {
        line.trim()
            == "read tests/features/fixtures/tools/user_reads_part_of_file/lines.txt 2-2 limit=1"
    }));
    send_scenario_response(&second_request, "read_part_of_file", 2).await;
    let expected_responses: &[&str] = &["Line 2 is:", "Second line"];
    application
        .wait_for_screen(|screen| {
            let screen = read_screen(screen);
            expected_responses
                .iter()
                .all(|expected| screen.contains(expected))
        })
        .await;
    assert!(read_history(&screen).contains("2  Second line"));
}

#[tokio::test]
async fn user_scrolls_through_file_read_and_aborts_response() {
    let (address, mut requests) = RecordedProvider::new().start_openai().await;
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_openai(&address)
        .write()
        .expect("the application snapshot can be written");
    let mut application = build_test_app(home.path())
        .with_arguments(&["--tools", "read"])
        .build_clipboard_command(vec!["true".to_owned()])
        .run();
    application.send_message("what do you think is biggest tech debt? write plan with all details");
    let request = receive_request(&mut requests).await;
    send_response_bytes(
        &request,
        include_str!(
            "../fixtures/ask_model_to_write_technical_debt_plan/openai/v1-responses/0003.response.txt"
        ),
    )
    .await;
    let request = receive_request(&mut requests).await;
    let response = include_str!(
        "../fixtures/ask_model_to_write_technical_debt_plan/openai/v1-responses/0006.response.txt"
    );
    let streamed_events = response
        .split("\n\n")
        .take(16)
        .collect::<Vec<_>>()
        .join("\n\n")
        + "\n\n";
    send_response_bytes(&request, &streamed_events).await;
    application
        .wait_for_screen(|screen| read_history(screen).contains("Biggest technical debt"))
        .await;
    application.click_read("src/events.rs").await;
    let screen = application
        .wait_for_screen(|screen| read_history(screen).contains("connect_mcp_servers(application)"))
        .await;
    let history = read_history(&screen);
    application.press_key(crossterm::event::KeyCode::PageUp);
    application.press_key(crossterm::event::KeyCode::PageUp);
    application.press_key(crossterm::event::KeyCode::PageUp);
    let screen = application
        .wait_for_screen(|screen| {
            let current_history = read_history(screen);
            current_history != history && current_history.contains("tokio::select!")
        })
        .await;
    let anchored_history = read_history(&screen);
    let remaining_events = response
        .split("\n\n")
        .skip(16)
        .take(30)
        .collect::<Vec<_>>()
        .join("\n\n")
        + "\n\n";
    send_response_bytes(&request, &remaining_events).await;
    tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    let screen = application
        .wait_for_screen(|screen| read_history(screen) == anchored_history)
        .await;
    assert_eq!(read_history(&screen), anchored_history);
    application.press_control_end();
    application
        .wait_for_screen(|screen| read_history(screen).contains("Biggest technical debt"))
        .await;
    let following_events = response
        .split("\n\n")
        .skip(46)
        .take(40)
        .collect::<Vec<_>>()
        .join("\n\n")
        + "\n\n";
    send_response_bytes(&request, &following_events).await;
    application
        .wait_for_screen(|screen| read_history(screen).contains("synchronized"))
        .await;
    application.press_key(crossterm::event::KeyCode::Esc);
    application.press_key(crossterm::event::KeyCode::PageDown);
    application.press_key(crossterm::event::KeyCode::PageDown);
    application
        .wait_for_screen(|screen| read_history(screen).contains("Request was aborted"))
        .await;
}

#[tokio::test]
async fn user_reads_source_file() {
    let (address, mut requests) = RecordedProvider::new().start_openai().await;
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_openai(&address)
        .write()
        .expect("the application snapshot can be written");
    let mut application = build_test_app(home.path())
        .with_arguments(&["--tools", "read"])
        .build_clipboard_command(vec!["true".to_owned()])
        .run();
    application.send_message("Read tests/features/fixtures/tools/user_reads_source_file/fibonacci.rs using the read tool and show its exact contents.");
    let request = receive_request(&mut requests).await;
    send_response_bytes(
        &request,
        include_str!("../fixtures/read_source_file/openai/v1-responses/0001.response.txt"),
    )
    .await;
    let request = receive_request(&mut requests).await;
    let output = request.body["input"]
        .as_array()
        .expect("the conversation input is an array")
        .iter()
        .find(|item| item["type"] == "function_call_output")
        .expect("the model receives the file contents");
    assert_eq!(
        output["output"],
        include_str!("../fixtures/tools/user_reads_source_file/fibonacci.rs")
    );
    application
        .click_read("tests/features/fixtures/tools/user_reads_source_file/fibonacci.rs")
        .await;
    let screen = application
        .wait_for_screen(|screen| {
            read_history(screen).contains("1  fn fibonacci(number: u32) -> u64 {")
        })
        .await;
    let row = (0..screen.area.height)
        .find(|row| {
            (0..screen.area.width)
                .map(|column| screen[(column, *row)].symbol())
                .collect::<String>()
                .contains("1  fn fibonacci(number: u32) -> u64 {")
        })
        .expect("the numbered source line is visible");
    let line = (0..screen.area.width)
        .map(|column| screen[(column, row)].symbol())
        .collect::<String>();
    let keyword = u16::try_from(line.find("fn fibonacci").expect("the keyword is visible"))
        .expect("the keyword fits on screen");
    assert_eq!(
        screen[(keyword, row)].fg,
        ratatui::style::Color::Rgb(200, 78, 78)
    );
    assert_eq!(
        screen[(keyword + 3, row)].fg,
        ratatui::style::Color::Rgb(87, 161, 109)
    );
    send_response_bytes(
        &request,
        include_str!("../fixtures/read_source_file/openai/v1-responses/0002.response.txt"),
    )
    .await;
    let screen = application
        .wait_for_screen(|screen| {
            (0..screen.area.height)
                .any(|row| screen[(0, row)].symbol() == "f" && screen[(1, row)].symbol() == "n")
        })
        .await;
    let row = (0..screen.area.height)
        .find(|row| screen[(0, *row)].symbol() == "f" && screen[(1, *row)].symbol() == "n")
        .expect("the response code is visible");
    assert_eq!(screen[(0, row)].fg, ratatui::style::Color::Rgb(200, 78, 78));
    assert_eq!(
        screen[(3, row)].fg,
        ratatui::style::Color::Rgb(87, 161, 109)
    );
}

#[tokio::test]
async fn user_reads_nonexistent_file() {
    let (address, mut requests) = RecordedProvider::new().start().await;
    let application_home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(application_home.path())
        .build_configuration(
            serde_json::json!({"default_provider":"llama", "providers": {"llama": {
                "address": address, "default_model": "Inkling-2-Mini-UD-IQ3_XXS", "models": [
                    {"name":"Inkling-2-Mini-UD-IQ3_XXS", "thinking_level":"low"},
                    {"name":"Qwen3.8-27B-UD-IQ4_XS", "thinking_level":"low"}
                ]
            }}}),
        )
        .write()
        .expect("the application snapshot can be written");
    let mut application = build_test_app(application_home.path())
        .with_arguments(&["--tools", "read"])
        .run();
    application
        .wait_for_screen(|screen| read_bottom_line(screen).contains("Inkling-2-Mini-UD-IQ3_XXS"))
        .await;
    application.press_control_key(' ');
    application
        .wait_for_screen(|screen| read_bottom_line(screen).contains("Qwen3.8-27B-UD-IQ4_XS"))
        .await;
    application.send_message("Read missing.txt using the read tool and report the result.");
    let first_request = receive_request_or_error(&mut requests, &mut application).await;
    send_scenario_response(&first_request, "read_nonexistent_file", 1).await;
    let second_request = receive_request_or_error(&mut requests, &mut application).await;
    let messages = second_request.body["messages"]
        .as_array()
        .expect("the conversation is an array");
    let assistant = messages
        .iter()
        .find(|message| message["tool_calls"].is_array())
        .expect("the model requested a tool");
    assert_eq!(assistant["tool_calls"][0]["function"]["name"], "read");
    let arguments = assistant["tool_calls"][0]["function"]["arguments"]
        .as_str()
        .expect("the tool arguments are text");
    let arguments: serde_json::Value =
        serde_json::from_str(arguments).expect("the tool arguments are JSON");
    let expected_arguments = serde_json::json!({"path":"missing.txt"});
    assert_eq!(arguments, expected_arguments);
    let calls = assistant["tool_calls"]
        .as_array()
        .expect("the model returned tool calls");
    let expected_tool_results: &[&str] = &["Error:"];
    for call in calls {
        let tool_result = messages
            .iter()
            .find(|message| message["role"] == "tool" && message["tool_call_id"] == call["id"])
            .expect("the conversation contains the result for the tool call");
        let tool_content = tool_result["content"].as_str().expect("the result is text");
        for expected in expected_tool_results {
            assert!(tool_content.contains(expected), "{tool_content}");
        }
    }
    let tool_path = expected_arguments["path"]
        .as_str()
        .expect("the tool path is text");
    application
        .wait_for_screen(|screen| {
            let history = read_tool_history(screen);
            history
                .lines()
                .any(|line| line.trim_start().starts_with("read") && line.contains(tool_path))
                && expected_tool_results
                    .iter()
                    .all(|expected| history.contains(expected))
        })
        .await;
    send_scenario_response(&second_request, "read_nonexistent_file", 2).await;
    let expected_responses: &[&str] = &["I attempted to read", "failed"];
    application
        .wait_for_screen(|screen| {
            let screen = read_screen(screen);
            expected_responses
                .iter()
                .all(|expected| screen.contains(expected))
        })
        .await;
}

#[tokio::test]
async fn user_asks_model_to_describe_image_with_one_word() {
    use base64::Engine;

    let (address, mut requests) = RecordedProvider::new().start_openai().await;
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_openai(&address)
        .write()
        .expect("the application snapshot can be written");
    let mut application = build_test_app(home.path())
        .with_arguments(&["--tools", "read"])
        .build_clipboard_command(vec!["true".to_owned()])
        .run();
    let path = "tests/features/fixtures/mcp/blender/describe-image-with-one-word.png";
    application.send_message(&format!(
        "Read {path} using the read tool and describe the image in one word."
    ));
    let first_request = receive_request(&mut requests).await;
    let tools = first_request.body["tools"]
        .as_array()
        .expect("tools are available");
    let read = tools
        .iter()
        .find(|tool| tool["name"] == "read")
        .expect("read is available");
    assert!(
        read["description"]
            .as_str()
            .expect("description is text")
            .contains("image")
    );
    send_response_bytes(&first_request, include_str!("../fixtures/ask_model_to_describe_image_with_one_word/openai/v1-responses/0001.response.txt")).await;
    let second_request = receive_request(&mut requests).await;
    let input = second_request.body["input"]
        .as_array()
        .expect("input is an array");
    let call = input
        .iter()
        .find(|item| item["type"] == "function_call" && item["name"] == "read")
        .expect("model calls read");
    let arguments: serde_json::Value =
        serde_json::from_str(call["arguments"].as_str().expect("arguments are text"))
            .expect("arguments are JSON");
    assert_eq!(arguments["path"], path);
    let result = input
        .iter()
        .find(|item| item["type"] == "function_call_output" && item["call_id"] == call["call_id"])
        .expect("result follows call");
    let image = result["output"]
        .as_array()
        .expect("output contains image")
        .iter()
        .find(|item| item["type"] == "input_image")
        .expect("image is present");
    let image_url = image["image_url"].as_str().expect("image URL is text");
    let data = image_url
        .strip_prefix("data:image/png;base64,")
        .expect("image is PNG");
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(data)
        .expect("image data is base64");
    assert_eq!(
        bytes,
        std::fs::read(path).expect("image fixture is readable")
    );
    application.click_read(path).await;
    application
        .wait_for_screen(|screen| {
            let history = read_history(screen);
            history.contains(&format!("read {path}"))
                && history.contains("Read image file [image/png]")
        })
        .await;
    send_response_bytes(&second_request, include_str!("../fixtures/ask_model_to_describe_image_with_one_word/openai/v1-responses/0002.response.txt")).await;
    application
        .wait_for_screen(|screen| read_history(screen).contains("Molecule"))
        .await;
}

async fn verify_converted_image(
    path: &str,
    original_dimensions: &str,
    output_dimensions: (u32, u32),
    first_response: &str,
    second_response: &str,
) {
    use base64::Engine;
    use image::GenericImageView;

    let (address, mut requests) = RecordedProvider::new().start_openai().await;
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_openai(&address)
        .write()
        .expect("the application snapshot can be written");
    let mut application = build_test_app(home.path())
        .with_arguments(&["--tools", "read"])
        .build_clipboard_command(vec!["true".to_owned()])
        .run();
    application.send_message(&format!(
        "Read {path} using the read tool and describe the image in one word."
    ));
    let first_request = receive_request(&mut requests).await;
    send_response_bytes(&first_request, first_response).await;
    let second_request = receive_request(&mut requests).await;
    let input = second_request.body["input"]
        .as_array()
        .expect("input is an array");
    let call = input
        .iter()
        .find(|item| item["type"] == "function_call" && item["name"] == "read")
        .expect("model calls read");
    let arguments: serde_json::Value =
        serde_json::from_str(call["arguments"].as_str().expect("arguments are text"))
            .expect("arguments are JSON");
    assert_eq!(arguments["path"], path);
    let result = input
        .iter()
        .find(|item| item["type"] == "function_call_output" && item["call_id"] == call["call_id"])
        .expect("result follows call");
    let image = result["output"]
        .as_array()
        .expect("output contains image")
        .iter()
        .find(|item| item["type"] == "input_image")
        .expect("image is present");
    let data = image["image_url"]
        .as_str()
        .expect("image URL is text")
        .strip_prefix("data:image/jpeg;base64,")
        .expect("image is JPEG");
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(data)
        .expect("image data is base64");
    let decoded = image::load_from_memory_with_format(&bytes, image::ImageFormat::Jpeg)
        .expect("image is JPEG");
    assert_eq!(decoded.dimensions(), output_dimensions);
    let output = format!("{}x{}", output_dimensions.0, output_dimensions.1);
    application.click_read(path).await;
    application
        .wait_for_screen(|screen| {
            let history = read_history(screen);
            history.contains(&format!("read {path}"))
                && history.contains(original_dimensions)
                && history.contains(&output)
        })
        .await;
    send_response_bytes(&second_request, second_response).await;
    application
        .wait_for_screen(|screen| read_history(screen).contains("Cyberpunk."))
        .await;
}

#[tokio::test]
async fn user_asks_model_to_read_image_with_large_dimensions() {
    verify_converted_image("tests/features/fixtures/akira_blockout/akira.png", "2560x1600", (2000, 1250), include_str!("../fixtures/ask_model_to_read_image_with_large_dimensions/openai/v1-responses/0001.response.txt"), include_str!("../fixtures/ask_model_to_read_image_with_large_dimensions/openai/v1-responses/0002.response.txt")).await;
}

#[tokio::test]
async fn user_asks_model_to_read_large_image_file() {
    verify_converted_image(
        "tests/features/fixtures/mcp/blender/akira.bmp",
        "1999x1249",
        (1999, 1249),
        include_str!(
            "../fixtures/ask_model_to_read_large_image_file/openai/v1-responses/0001.response.txt"
        ),
        include_str!(
            "../fixtures/ask_model_to_read_large_image_file/openai/v1-responses/0002.response.txt"
        ),
    )
    .await;
}

#[tokio::test]
async fn user_asks_model_to_read_oversized_image_file() {
    let path = std::path::Path::new("target/image-limit-tests/oversized.png");
    std::fs::create_dir_all(path.parent().expect("image has a directory"))
        .expect("image directory exists");
    image::RgbaImage::new(1, 1)
        .save(path)
        .expect("image is saved");
    std::fs::OpenOptions::new()
        .write(true)
        .open(path)
        .expect("image can be opened")
        .set_len(32 * 1024 * 1024 + 1)
        .expect("image exceeds the size limit");
    verify_image_limit_error(
        path,
        include_str!(
            "../fixtures/ask_model_to_read_oversized_image_file/openai/v1-responses/0001.response.txt"
        ),
        "32 MiB",
    )
    .await;
    std::fs::remove_file(path).expect("image is removed");
}

#[tokio::test]
async fn user_asks_model_to_read_image_exceeding_dimension_limit() {
    let path = std::path::Path::new("target/image-limit-tests/overdimension.png");
    std::fs::create_dir_all(path.parent().expect("image has a directory"))
        .expect("image directory exists");
    image::RgbaImage::new(8_001, 1)
        .save(path)
        .expect("image is saved");
    verify_image_limit_error(
        path,
        include_str!("../fixtures/ask_model_to_read_image_exceeding_dimension_limit/openai/v1-responses/0001.response.txt"),
        "8000 pixels",
    ).await;
    std::fs::remove_file(path).expect("image is removed");
}

async fn verify_image_limit_error(path: &std::path::Path, response: &str, expected_error: &str) {
    let (address, mut requests) = RecordedProvider::new().start_openai().await;
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_openai(&address)
        .write()
        .expect("the application snapshot can be written");
    let mut application = build_test_app(home.path())
        .with_arguments(&["--tools", "read"])
        .run();
    application.send_message(&format!(
        "Read {} using the read tool and describe the image.",
        path.display()
    ));
    let request = receive_request(&mut requests).await;
    send_response_bytes(&request, response).await;
    let request = receive_request(&mut requests).await;
    let input = request.body["input"]
        .as_array()
        .expect("provider input is available");
    let call = input
        .iter()
        .find(|item| item["type"] == "function_call" && item["name"] == "read")
        .expect("the model calls read");
    let result = input
        .iter()
        .find(|item| item["type"] == "function_call_output" && item["call_id"] == call["call_id"])
        .expect("the model receives the result");
    assert!(
        result["output"]
            .as_str()
            .expect("the result is an error")
            .contains(expected_error)
    );
    application
        .wait_for_screen(|screen| read_history(screen).contains(expected_error))
        .await;
}
