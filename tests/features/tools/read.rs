use crate::features::support::{build_app_snapshot, build_test_app};

use super::{
    super::support::read_tool_history,
    super::support::{
        RecordedProvider, get_tool_output, read_bottom_line, read_history, read_screen,
        receive_request, receive_request_or_error,
    },
};

fn find_read_row(screen: &ratatui::buffer::Buffer, path: &str) -> Option<u16> {
    let heading = format!("read {path}");
    (2..screen.area.height.saturating_sub(4)).find(|&row| {
        (0..screen.area.width)
            .map(|column| screen[(column, row)].symbol())
            .collect::<String>()
            .starts_with(&heading)
    })
}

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
        .find(|(_, line)| line.contains("read lines.txt"))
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
    let path = std::path::Path::new("/tmp/shodan-feature-tests/large.txt");
    std::fs::create_dir_all(path.parent().expect("the path has a parent"))
        .expect("the directory can be created");
    let content = "x\n".repeat(1001);
    std::fs::write(path, &content).expect("the file can be written");
    let (address, mut requests) = RecordedProvider::build_openai()
        .with_response(include_str!(
            "../fixtures/openai/continue_reading_large_file/0001.response.txt"
        ))
        .with_response(include_str!(
            "../fixtures/openai/continue_reading_large_file/0002.response.txt"
        ))
        .with_response(include_str!(
            "../fixtures/openai/continue_reading_large_file/0003.response.txt"
        ))
        .start()
        .await;
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_openai(&address)
        .write()
        .expect("the application snapshot can be written");
    let mut application = build_test_app(home.path())
        .with_arguments(&["--tools", "read"])
        .run();
    application.send_message("Read the entire file /tmp/shodan-feature-tests/large.txt.");
    receive_request(&mut requests).await;
    let request = receive_request(&mut requests).await;
    let first_result = get_last_read_result(&request).to_owned();
    assert!(first_result.contains("Use offset=1001"));
    assert_eq!(first_result.matches("x\n").count(), 1000);
    let request = receive_request(&mut requests).await;
    assert_eq!(get_last_read_result(&request), "x\n");
    application
        .wait_for_screen(|screen| {
            let history = read_tool_history(screen);
            history.contains("read /tmp/shodan-feature-tests/large.txt 1-1000")
                && history.contains("read /tmp/shodan-feature-tests/large.txt 1001-1001")
        })
        .await;
    application.stop().await;
    std::fs::remove_file(path).expect("the file can be removed");
}

#[tokio::test]
async fn user_continues_reading_long_line() {
    let path = std::path::Path::new("/tmp/shodan-feature-tests/long.txt");
    std::fs::create_dir_all(path.parent().expect("the path has a parent"))
        .expect("the directory can be created");
    let content = format!("{}\n", "é".repeat(10241));
    std::fs::write(path, &content).expect("the file can be written");
    let (address, mut requests) = RecordedProvider::build_openai()
        .with_response(include_str!(
            "../fixtures/openai/continue_reading_long_line/0001.response.txt"
        ))
        .with_response(include_str!(
            "../fixtures/openai/continue_reading_long_line/0002.response.txt"
        ))
        .with_response(include_str!(
            "../fixtures/openai/continue_reading_long_line/0003.response.txt"
        ))
        .start()
        .await;
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_openai(&address)
        .write()
        .expect("the application snapshot can be written");
    let mut application = build_test_app(home.path())
        .with_arguments(&["--tools", "read"])
        .run();
    application.send_message("Read the entire file /tmp/shodan-feature-tests/long.txt.");
    receive_request(&mut requests).await;
    let request = receive_request(&mut requests).await;
    let first_result = get_last_read_result(&request).to_owned();
    let (first_part, instruction) = first_result
        .split_once("\n[Line 1 continues.")
        .expect("the result includes continuation instructions");
    assert!(instruction.contains("byteOffset=20480"));
    assert_eq!(first_part.len(), 20480);
    let request = receive_request(&mut requests).await;
    let second_part = get_last_read_result(&request);
    assert_eq!(format!("{first_part}{second_part}"), content);
    application.stop().await;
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

#[tokio::test]
async fn user_toggles_read_result() {
    let workspace = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/features/fixtures/assets/workspace/project"
    );
    let (address, mut requests) = RecordedProvider::build_llama()
        .with_response(include_str!(
            "../fixtures/llama/read_file/0001.response.txt"
        ))
        .with_response(include_str!(
            "../fixtures/llama/read_file/0002.response.txt"
        ))
        .start_paused()
        .await;
    let application_home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(application_home.path())
        .build_configuration(
            serde_json::json!({"default_provider":"llama", "providers": {"llama": {
                "address": address, "default_model": "Qwen3.8-27B-UD-IQ4_XS", "models": [
                    {"name":"Qwen3.8-27B-UD-IQ4_XS", "thinking_level":"low"}
                ]
            }}}),
        )
        .write()
        .expect("the application snapshot can be written");
    let mut application = build_test_app(application_home.path())
        .with_arguments(&["--working-directory", workspace, "--tools", "read"])
        .run();
    application.send_message("Read greeting.txt using the read tool and show its exact contents.");
    let mut first_request = receive_request_or_error(&mut requests, &mut application).await;
    crate::features::support::send_response(&mut first_request).await;
    let mut second_request = receive_request_or_error(&mut requests, &mut application).await;
    let messages = second_request.body["input"]
        .as_array()
        .expect("the conversation is an array");
    let assistant = messages
        .iter()
        .find(|message| message["type"] == "function_call")
        .expect("the model requested a tool");
    assert_eq!(assistant["name"], "read");
    let arguments = assistant["arguments"]
        .as_str()
        .expect("the tool arguments are text");
    let arguments: serde_json::Value =
        serde_json::from_str(arguments).expect("the tool arguments are JSON");
    let expected_arguments = serde_json::json!({"path":"greeting.txt"});
    assert_eq!(arguments, expected_arguments);
    let tool_content = get_tool_output(&second_request, "read")
        .as_str()
        .expect("the result is text");
    assert!(tool_content.contains("Hello, Shodan!"), "{tool_content}");
    let tool_path = expected_arguments["path"]
        .as_str()
        .expect("the tool path is text");
    let screen = application
        .wait_for_screen(|screen| {
            read_tool_history(screen).contains(&format!("read {tool_path} 1-1"))
        })
        .await;
    assert!(!read_tool_history(&screen).contains("Hello, Shodan!"));
    application.click_read(tool_path).await;
    let screen = application
        .wait_for_screen(|screen| read_tool_history(screen).contains("1  Hello, Shodan!"))
        .await;
    assert_file_result_is_visible(&screen, tool_path);
    let result_row = (0..screen.area.height)
        .find(|&row| {
            (0..screen.area.width)
                .map(|column| screen[(column, row)].symbol())
                .collect::<String>()
                .contains("1  Hello, Shodan!")
        })
        .expect("the file contents are visible");
    application.scroll_mouse(
        crossterm::event::MouseEventKind::Down(crossterm::event::MouseButton::Left),
        5,
        result_row,
    );
    application.scroll_mouse(
        crossterm::event::MouseEventKind::Up(crossterm::event::MouseButton::Left),
        5,
        result_row,
    );
    application
        .wait_for_screen(|screen| !read_tool_history(screen).contains("1  Hello, Shodan!"))
        .await;
    crate::features::support::send_response(&mut second_request).await;
    application
        .wait_for_screen(|screen| {
            let screen = read_screen(screen);
            screen.contains("The exact contents") && screen.contains("Hello, Shodan!")
        })
        .await;
}

#[tokio::test]
async fn user_reads_part_of_file() {
    let workspace = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/features/fixtures/assets/workspace/project"
    );
    let (address, mut requests) = RecordedProvider::build_llama()
        .with_response(include_str!(
            "../fixtures/llama/read_part_of_file/0001.response.txt"
        ))
        .with_response(include_str!(
            "../fixtures/llama/read_part_of_file/0002.response.txt"
        ))
        .start_paused()
        .await;
    let application_home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(application_home.path())
        .build_configuration(
            serde_json::json!({"default_provider":"llama", "providers": {"llama": {
                "address": address, "default_model": "Qwen3.8-27B-UD-IQ4_XS", "models": [
                    {"name":"Qwen3.8-27B-UD-IQ4_XS", "thinking_level":"low"}
                ]
            }}}),
        )
        .write()
        .expect("the application snapshot can be written");
    let mut application = build_test_app(application_home.path())
        .with_arguments(&["--working-directory", workspace, "--tools", "read"])
        .build_clipboard_command(vec!["true".to_owned()])
        .run();
    application.send_message("Read only line 2 of lines.txt using the read tool with offset 2 and limit 1. Show the exact line.");
    let mut first_request = receive_request_or_error(&mut requests, &mut application).await;
    crate::features::support::send_response(&mut first_request).await;
    let mut second_request = receive_request_or_error(&mut requests, &mut application).await;
    let messages = second_request.body["input"]
        .as_array()
        .expect("the conversation is an array");
    let assistant = messages
        .iter()
        .find(|message| message["type"] == "function_call")
        .expect("the model requested a tool");
    assert_eq!(assistant["name"], "read");
    let arguments = assistant["arguments"]
        .as_str()
        .expect("the tool arguments are text");
    let arguments: serde_json::Value =
        serde_json::from_str(arguments).expect("the tool arguments are JSON");
    let expected_arguments = serde_json::json!({
        "path": "lines.txt",
        "offset": 2,
        "limit": 1
    });
    assert_eq!(arguments, expected_arguments);
    let calls = messages
        .iter()
        .filter(|item| item["type"] == "function_call");
    let expected_tool_results: &[&str] = &["Second line"];
    for call in calls {
        let tool_result = messages
            .iter()
            .find(|message| {
                message["type"] == "function_call_output" && message["call_id"] == call["call_id"]
            })
            .expect("the conversation contains the result for the tool call");
        let tool_content = tool_result["output"].as_str().expect("the result is text");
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
    assert!(
        history
            .lines()
            .any(|line| { line.trim() == "read lines.txt 2-2 limit=1" })
    );
    crate::features::support::send_response(&mut second_request).await;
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
    let workspace = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/features/fixtures/assets/workspace/project"
    );
    let response = include_str!("../fixtures/openai/read_source_file/0002.response.txt");
    let text_deltas: Vec<_> = response
        .match_indices("event: response.output_text.delta")
        .map(|(index, _)| index)
        .collect();
    let (first_end, second_end, third_end, fourth_end) = (
        text_deltas[5],
        text_deltas[25],
        text_deltas[35],
        text_deltas[45],
    );
    let (address, mut requests) = RecordedProvider::build_openai()
        .with_response(include_str!(
            "../fixtures/openai/read_source_file/0001.response.txt"
        ))
        .with_partial_response(
            response,
            [
                0..first_end,
                first_end..second_end,
                second_end..third_end,
                third_end..fourth_end,
            ],
        )
        .start_paused()
        .await;
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_openai(&address)
        .write()
        .expect("the application snapshot can be written");
    let mut application = build_test_app(home.path())
        .with_arguments(&["--working-directory", workspace, "--tools", "read"])
        .with_terminal_size(100, 12)
        .run();
    let path = "src/fibonacci.rs";
    application.send_message(&format!(
        "Read {path} using the read tool and show its contents."
    ));
    let mut request = receive_request(&mut requests).await;
    crate::features::support::send_response(&mut request).await;
    let mut request = receive_request(&mut requests).await;
    crate::features::support::send_response(&mut request).await;
    let screen = application
        .wait_for_screen(|screen| {
            let history = read_history(screen);
            history.contains(&format!("read {path} 1-")) && history.contains("fn fibonacci")
        })
        .await;
    let row = find_read_row(&screen, path).expect("the read request is visible");
    application.scroll_mouse(
        crossterm::event::MouseEventKind::Down(crossterm::event::MouseButton::Left),
        0,
        row,
    );
    application.enter_text("draft");
    application
        .wait_for_screen(|screen| read_screen(screen).contains("draft"))
        .await;
    crate::features::support::send_response(&mut request).await;
    let screen = application
        .wait_for_screen(|screen| read_history(screen).contains("let mut previous"))
        .await;
    assert_ne!(find_read_row(&screen, path), Some(row));
    application.scroll_mouse(
        crossterm::event::MouseEventKind::Up(crossterm::event::MouseButton::Left),
        0,
        row,
    );
    application.press_control_key('l');
    application.press_key(crossterm::event::KeyCode::PageUp);
    let screen = application
        .wait_for_screen(|screen| read_history(screen).contains("2      let mut previous"))
        .await;
    let anchored_history = read_history(&screen);
    crate::features::support::send_response(&mut request).await;
    tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    let screen = application
        .wait_for_screen(|screen| read_history(screen) == anchored_history)
        .await;
    assert_eq!(read_history(&screen), anchored_history);
    application.press_control_end();
    application
        .wait_for_screen(|screen| read_history(screen).contains("let mut previous"))
        .await;
    crate::features::support::send_response(&mut request).await;
    application
        .wait_for_screen(|screen| read_history(screen).contains("for _ in"))
        .await;
    application.press_key(crossterm::event::KeyCode::Esc);
    application
        .wait_for_screen(|screen| read_history(screen).contains("Request was aborted"))
        .await;
}

#[tokio::test]
async fn user_reads_source_file() {
    let workspace = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/features/fixtures/assets/workspace/project"
    );
    let (address, mut requests) = RecordedProvider::build_openai()
        .with_response(include_str!(
            "../fixtures/openai/read_source_file/0001.response.txt"
        ))
        .with_response(include_str!(
            "../fixtures/openai/read_source_file/0002.response.txt"
        ))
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
    application
        .send_message("Read src/fibonacci.rs using the read tool and show its exact contents.");
    let mut request = receive_request(&mut requests).await;
    let mut draw = application.pause_next_draw();
    application.press_key(crossterm::event::KeyCode::PageDown);
    draw.wait_until_started().await;
    crate::features::support::send_response(&mut request).await;
    let mut request = receive_request(&mut requests).await;
    draw.resume();
    let output = request.body["input"]
        .as_array()
        .expect("the conversation input is an array")
        .iter()
        .find(|item| item["type"] == "function_call_output")
        .expect("the model receives the file contents");
    assert_eq!(
        output["output"],
        include_str!("../fixtures/assets/workspace/project/src/fibonacci.rs")
    );
    application.click_read("src/fibonacci.rs").await;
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
    crate::features::support::send_response(&mut request).await;
    let screen = application
        .wait_for_screen(|screen| {
            (0..screen.area.height).any(|row| {
                (0..screen.area.width)
                    .map(|column| screen[(column, row)].symbol())
                    .collect::<String>()
                    .starts_with("fn fibonacci")
            })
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
    let (address, mut requests) = RecordedProvider::build_llama()
        .with_response(include_str!(
            "../fixtures/llama/read_nonexistent_file/0001.response.txt"
        ))
        .with_response(include_str!(
            "../fixtures/llama/read_nonexistent_file/0002.response.txt"
        ))
        .start_paused()
        .await;
    let application_home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(application_home.path())
        .build_configuration(
            serde_json::json!({"default_provider":"llama", "providers": {"llama": {
                "address": address, "default_model": "inkling2-code", "models": [
                    {"name":"inkling2-code", "thinking_level":"low"},
                    {"name":"Qwen3.8-27B-UD-IQ4_XS", "thinking_level":"low", "hotkey":"ctrl+1"}
                ]
            }}}),
        )
        .write()
        .expect("the application snapshot can be written");
    let mut application = build_test_app(application_home.path())
        .with_arguments(&["--tools", "read"])
        .run();
    application
        .wait_for_screen(|screen| read_bottom_line(screen).contains("inkling2-code"))
        .await;
    application.press_control_key('1');
    application
        .wait_for_screen(|screen| read_bottom_line(screen).contains("Qwen3.8-27B-UD-IQ4_XS"))
        .await;
    application.send_message("Read missing.txt using the read tool and report the result.");
    let mut first_request = receive_request_or_error(&mut requests, &mut application).await;
    crate::features::support::send_response(&mut first_request).await;
    let mut second_request = receive_request_or_error(&mut requests, &mut application).await;
    let messages = second_request.body["input"]
        .as_array()
        .expect("the conversation is an array");
    let assistant = messages
        .iter()
        .find(|message| message["type"] == "function_call")
        .expect("the model requested a tool");
    assert_eq!(assistant["name"], "read");
    let arguments = assistant["arguments"]
        .as_str()
        .expect("the tool arguments are text");
    let arguments: serde_json::Value =
        serde_json::from_str(arguments).expect("the tool arguments are JSON");
    let expected_arguments = serde_json::json!({"path":"missing.txt"});
    assert_eq!(arguments, expected_arguments);
    let calls = messages
        .iter()
        .filter(|item| item["type"] == "function_call");
    let expected_tool_results: &[&str] = &["Error:"];
    for call in calls {
        let tool_result = messages
            .iter()
            .find(|message| {
                message["type"] == "function_call_output" && message["call_id"] == call["call_id"]
            })
            .expect("the conversation contains the result for the tool call");
        let tool_content = tool_result["output"].as_str().expect("the result is text");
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
    crate::features::support::send_response(&mut second_request).await;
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

    let (address, mut requests) = RecordedProvider::build_openai()
        .with_response(include_str!(
            "../fixtures/openai/describe_image/0001.response.txt"
        ))
        .with_response(include_str!(
            "../fixtures/openai/describe_image/0002.response.txt"
        ))
        .start_paused()
        .await;
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_openai(&address)
        .write()
        .expect("the application snapshot can be written");
    let mut application = build_test_app(home.path())
        .with_arguments(&["--tools", "read"])
        .build_clipboard_command(vec!["true".to_owned()])
        .run();
    let path = "tests/features/fixtures/assets/molecule.png";
    application.send_message(&format!(
        "Read {path} using the read tool and describe the image in one word."
    ));
    let mut first_request = receive_request(&mut requests).await;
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
    crate::features::support::send_response(&mut first_request).await;
    let mut second_request = receive_request(&mut requests).await;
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
    crate::features::support::send_response(&mut second_request).await;
    application
        .wait_for_screen(|screen| read_history(screen).contains("Molecule"))
        .await;
}

#[tokio::test]
async fn user_asks_image_disabled_model_to_read_image() {
    let (address, mut requests) = RecordedProvider::build_openai()
        .with_response(include_str!(
            "../fixtures/openai/describe_image/0001.response.txt"
        ))
        .with_response(include_str!(
            "../fixtures/openai/describe_image/0002.response.txt"
        ))
        .start_paused()
        .await;
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_openai(&address)
        .write()
        .expect("the application snapshot can be written");
    let settings_path = home.path().join(".shodan/settings.json");
    let mut settings: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&settings_path).expect("the settings can be read"))
            .expect("the settings are JSON");
    settings["providers"]["openai"]["default_model"] = "inkling2-code".into();
    settings["providers"]["openai"]["models"][0]["name"] = "inkling2-code".into();
    settings["providers"]["openai"]["models"][0]["image"] = false.into();
    std::fs::write(&settings_path, settings.to_string()).expect("the settings can be written");

    let mut application = build_test_app(home.path())
        .with_arguments(&["--tools", "read"])
        .run();
    let path = "tests/features/fixtures/assets/molecule.png";
    application.send_message(&format!("Read {path} using the read tool."));
    let mut first_request = receive_request(&mut requests).await;
    crate::features::support::send_response(&mut first_request).await;
    let mut second_request = receive_request(&mut requests).await;
    let result = get_last_read_result(&second_request);
    assert!(result.contains("Image omitted: the selected model does not support image input."));
    application.click_read(path).await;
    application
        .wait_for_screen(|screen| {
            read_history(screen)
                .contains("Image omitted: the selected model does not support image input.")
        })
        .await;
    crate::features::support::send_response(&mut second_request).await;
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

    let (address, mut requests) = RecordedProvider::build_openai()
        .with_response(first_response)
        .with_response(second_response)
        .start_paused()
        .await;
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
    let mut first_request = receive_request(&mut requests).await;
    crate::features::support::send_response(&mut first_request).await;
    let mut second_request = receive_request(&mut requests).await;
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
    crate::features::support::send_response(&mut second_request).await;
    application
        .wait_for_screen(|screen| read_history(screen).contains("Cyberpunk."))
        .await;
}

#[tokio::test]
async fn user_asks_model_to_read_image_with_large_dimensions() {
    verify_converted_image(
        "tests/features/fixtures/assets/akira.png",
        "2560x1600",
        (2000, 1250),
        include_str!(
            "../fixtures/openai/ask_model_to_read_image_with_large_dimensions/0001.response.txt"
        ),
        include_str!(
            "../fixtures/openai/ask_model_to_read_image_with_large_dimensions/0002.response.txt"
        ),
    )
    .await;
}

#[tokio::test]
async fn user_asks_model_to_read_large_image_file() {
    verify_converted_image(
        "tests/features/fixtures/assets/akira.bmp",
        "1999x1249",
        (1999, 1249),
        include_str!("../fixtures/openai/ask_model_to_read_large_image_file/0001.response.txt"),
        include_str!("../fixtures/openai/ask_model_to_read_large_image_file/0002.response.txt"),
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
        include_str!("../fixtures/openai/ask_model_to_read_oversized_image_file/0001.response.txt"),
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
        include_str!(
            "../fixtures/openai/ask_model_to_read_image_exceeding_dimension_limit/0001.response.txt"
        ),
        "8000 pixels",
    )
    .await;
    std::fs::remove_file(path).expect("image is removed");
}

async fn verify_image_limit_error(path: &std::path::Path, response: &str, expected_error: &str) {
    let (address, mut requests) = RecordedProvider::build_openai()
        .with_response(response)
        .with_response(response)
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
    application.send_message(&format!(
        "Read {} using the read tool and describe the image.",
        path.display()
    ));
    let mut request = receive_request(&mut requests).await;
    crate::features::support::send_response(&mut request).await;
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
