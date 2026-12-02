use std::fmt::Write as _;

use crossterm::event::KeyCode;
use shodan::settings::build_settings;

use super::super::support::{
    RecordedProvider, create_home, read_bottom_line, read_history, read_screen,
    receive_request_or_error, run_test_application, send_response_bytes,
};

fn inkling_server() -> RecordedProvider {
    RecordedProvider::new()
}

fn tool_scenario_stream(scenario: &str, response_number: usize) -> String {
    format!("tests/features/fixtures/llama/tools/{scenario}/response-{response_number}.txt")
}

async fn is_process_running(command_pattern: &str) -> bool {
    tokio::process::Command::new("pgrep")
        .arg("-f")
        .arg(command_pattern)
        .output()
        .await
        .expect("the process list can be queried")
        .status
        .success()
}

async fn wait_for_tool_process_start(command_pattern: &str) {
    let start_timeout = std::time::Duration::from_secs(5);
    let deadline = tokio::time::Instant::now() + start_timeout;
    while tokio::time::Instant::now() < deadline {
        if is_process_running(command_pattern).await {
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    panic!("the command never started running: {command_pattern}");
}

async fn wait_for_tool_process_death(command_pattern: &str) {
    let death_timeout = std::time::Duration::from_secs(5);
    let deadline = tokio::time::Instant::now() + death_timeout;
    while tokio::time::Instant::now() < deadline {
        if !is_process_running(command_pattern).await {
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    panic!("the aborted command keeps running: {command_pattern}");
}

fn assert_command_and_result_are_visible(screen: &ratatui::buffer::Buffer) {
    let command_row = (0..screen.area.height)
        .find(|row| {
            (0..screen.area.width)
                .map(|column| screen[(column, *row)].symbol())
                .collect::<String>()
                .starts_with("$ echo hello")
        })
        .expect("the command is visible");
    for row in command_row - 1..=command_row + 3 {
        for column in 0..screen.area.width {
            assert_eq!(
                screen[(column, row)].bg,
                ratatui::style::Color::Rgb(38, 34, 41)
            );
            if row == command_row - 1 || row == command_row + 3 {
                assert_eq!(screen[(column, row)].symbol(), " ");
            }
        }
    }
    for row in [command_row - 2, command_row + 4] {
        assert_eq!(screen[(0, row)].bg, ratatui::style::Color::Rgb(27, 22, 31));
    }
    let separator = (0..screen.area.width)
        .map(|column| screen[(column, command_row + 1)].symbol())
        .collect::<String>();
    assert_eq!(separator.trim(), "");
    let output = (0..screen.area.width)
        .map(|column| screen[(column, command_row + 2)].symbol())
        .collect::<String>();
    assert_eq!(output.trim(), "hello");
    assert_ne!(screen[(2, command_row)].fg, screen[(7, command_row)].fg);
}

#[tokio::test]
async fn user_reads_full_command_output() {
    let (address, mut requests) = RecordedProvider::new().start_openai().await;
    let home = super::super::support::create_openai_home(&address);
    let settings =
        build_settings(home.path().to_owned(), Vec::new()).expect("the settings can be built");
    let application = run_test_application(settings);
    application.send_message("Run the command and report whether output was truncated.");
    let request = super::super::support::receive_request(&mut requests).await;
    send_response_bytes(
        &request,
        include_str!("../fixtures/openai/tools/user_reads_full_command_output/response-1.txt"),
    )
    .await;
    let request = super::super::support::receive_request(&mut requests).await;
    let output = request.body["input"]
        .as_array()
        .expect("the input is an array")
        .iter()
        .find(|item| item["type"] == "function_call_output")
        .expect("the model receives the command result")["output"]
        .as_str()
        .expect("the result is text");
    let (displayed, log_path) = output
        .split_once("\n[output truncated; full log: ")
        .expect("the result identifies the full log");
    let log_path = log_path
        .strip_suffix(']')
        .expect("the log path is complete");
    let log = std::fs::read(log_path).expect("the full log can be read");
    let mut expected_lines = String::new();
    for number in 1..=1100 {
        write!(expected_lines, "out-{number:04}\nerr-{number:04}\n")
            .expect("writing to a string succeeds");
    }
    let expected_log = format!("{}{}\nEND\n", expected_lines, "Z".repeat(60000));
    assert_eq!(log, expected_log.as_bytes());
    assert!(displayed.len() <= 20 * 1024);
    assert_eq!(displayed.as_bytes(), &log[log.len() - displayed.len()..]);
    assert!(displayed.ends_with("\nEND\n"));
    std::fs::remove_file(log_path).expect("the log can be removed");
}

#[tokio::test]
async fn user_reads_end_of_long_command_output() {
    let (address, mut requests) = RecordedProvider::new().start_openai().await;
    let home = super::super::support::create_openai_home(&address);
    let settings =
        build_settings(home.path().to_owned(), Vec::new()).expect("the settings can be built");
    let application = run_test_application(settings);
    application.send_message("Run seq 1 1200 and report whether output was truncated.");
    let request = super::super::support::receive_request(&mut requests).await;
    send_response_bytes(
        &request,
        include_str!(
            "../fixtures/openai/tools/user_reads_end_of_long_command_output/response-1.txt"
        ),
    )
    .await;
    let request = super::super::support::receive_request(&mut requests).await;
    let output = request.body["input"]
        .as_array()
        .expect("the input is an array")
        .iter()
        .find(|item| item["type"] == "function_call_output")
        .expect("the model receives the command result")["output"]
        .as_str()
        .expect("the result is text");
    let (displayed, log_path) = output
        .split_once("\n[output truncated; full log: ")
        .expect("the result identifies the full log");
    let log_path = log_path
        .strip_suffix(']')
        .expect("the log path is complete");
    let mut expected_output = String::new();
    let mut expected_log = String::new();
    for number in 1..=1200 {
        writeln!(expected_log, "{number}").expect("writing to a string succeeds");
        if number >= 201 {
            writeln!(expected_output, "{number}").expect("writing to a string succeeds");
        }
    }
    assert_eq!(displayed, expected_output);
    assert_eq!(
        std::fs::read_to_string(log_path).expect("the log can be read"),
        expected_log
    );
    std::fs::remove_file(log_path).expect("the log can be removed");
}

#[tokio::test]
async fn user_runs_command() {
    let (address, mut requests) = inkling_server()
        .mock_stream(
            "Inkling-2-Mini-UD-IQ3_XXS",
            &tool_scenario_stream("user_runs_command", 1),
        )
        .start()
        .await;
    let home = create_home(serde_json::json!({
        "default_provider": "llama",
        "providers": {
            "llama": {
                "address": address,
                "default_model": "Inkling-2-Mini-UD-IQ3_XXS",
                "models": [
                    {
                        "name": "Inkling-2-Mini-UD-IQ3_XXS",
                        "thinking_level": "low"
                    },
                    {
                        "name": "Qwen3.8-27B-UD-IQ4_XS",
                        "thinking_level": "low"
                    }
                ]
            }
        }
    }));
    let settings =
        build_settings(home.path().to_owned(), Vec::new()).expect("the settings can be built");
    let mut application = run_test_application(settings);
    application
        .wait_for_screen(|screen| read_bottom_line(screen).contains("Inkling-2-Mini-UD-IQ3_XXS"))
        .await;
    application
        .send_message("Run the command echo hello using the bash tool. Show the exact output.");
    receive_request_or_error(&mut requests, &mut application).await;
    application
        .wait_for_screen(|screen| read_history(screen).contains("$ echo hello"))
        .await;
    let second_request = receive_request_or_error(&mut requests, &mut application).await;
    let screen = application
        .wait_for_screen(|screen| {
            let history = read_history(screen);
            history.contains("$ echo hello") && history.matches("hello").count() >= 3
        })
        .await;
    assert_command_and_result_are_visible(&screen);
    let messages = second_request.body["messages"]
        .as_array()
        .expect("the conversation is an array");
    let assistant = messages
        .iter()
        .find(|message| message["tool_calls"].is_array())
        .expect("the model requested a tool");
    assert_eq!(assistant["tool_calls"][0]["function"]["name"], "bash");
    let tool_result = messages
        .iter()
        .find(|message| {
            message["role"] == "tool" && message["tool_call_id"] == assistant["tool_calls"][0]["id"]
        })
        .expect("the conversation contains the result for the tool call");
    let tool_content = tool_result["content"].as_str().expect("the result is text");
    assert!(tool_content.contains("hello"), "{tool_content}");
    send_response_bytes(
        &second_request,
        include_str!("../fixtures/llama/tools/user_runs_command/response-2.txt"),
    )
    .await;
    application
        .wait_for_screen(|screen| {
            let last_line = (0..screen.area.height.saturating_sub(4))
                .map(|row| {
                    (0..screen.area.width)
                        .map(|column| screen[(column, row)].symbol())
                        .collect::<String>()
                })
                .rfind(|line| !line.trim().is_empty());
            read_bottom_line(screen).contains('⏱')
                && last_line.is_some_and(|line| line.trim() == "hello")
        })
        .await;
}

fn assert_failed_command_style(screen: &ratatui::buffer::Buffer, command_row: u16) {
    for column in 0..screen.area.width {
        assert_eq!(
            screen[(column, command_row - 1)].bg,
            ratatui::style::Color::Rgb(73, 30, 39)
        );
        assert_eq!(screen[(column, command_row - 1)].symbol(), " ");
        assert_eq!(
            screen[(column, command_row)].bg,
            ratatui::style::Color::Rgb(73, 30, 39)
        );
        assert_eq!(
            screen[(column, command_row + 1)].bg,
            ratatui::style::Color::Rgb(73, 30, 39)
        );
        assert_eq!(screen[(column, command_row + 1)].symbol(), " ");
    }
    for column in 0.."$ exit 3".len() {
        let column = u16::try_from(column).expect("the command fits on screen");
        assert_eq!(
            screen[(column, command_row)].fg,
            ratatui::style::Color::Rgb(200, 195, 185)
        );
    }
}

#[tokio::test]
async fn user_is_informed_when_command_fails() {
    let (address, mut requests) = inkling_server()
        .mock_stream(
            "Inkling-2-Mini-UD-IQ3_XXS",
            &tool_scenario_stream("user_is_informed_when_command_fails", 1),
        )
        .mock_stream(
            "Inkling-2-Mini-UD-IQ3_XXS",
            &tool_scenario_stream("user_is_informed_when_command_fails", 2),
        )
        .start()
        .await;
    let home = create_home(serde_json::json!({
        "default_provider": "llama",
        "providers": {
            "llama": {
                "address": address,
                "default_model": "Inkling-2-Mini-UD-IQ3_XXS",
                "models": [
                    {
                        "name": "Inkling-2-Mini-UD-IQ3_XXS",
                        "thinking_level": "low"
                    },
                    {
                        "name": "Qwen3.8-27B-UD-IQ4_XS",
                        "thinking_level": "low"
                    }
                ]
            }
        }
    }));
    let settings =
        build_settings(home.path().to_owned(), Vec::new()).expect("the settings can be built");
    let mut application = run_test_application(settings);
    application
        .wait_for_screen(|screen| read_bottom_line(screen).contains("Inkling-2-Mini-UD-IQ3_XXS"))
        .await;
    application
        .send_message("Run the command exit 3 using the bash tool and report what happened.");
    receive_request_or_error(&mut requests, &mut application).await;
    application
        .wait_for_screen(|screen| read_history(screen).contains("$ exit 3"))
        .await;
    let second_request = receive_request_or_error(&mut requests, &mut application).await;
    let screen = application
        .wait_for_screen(|screen| read_history(screen).contains("Command failed with exit code 3"))
        .await;
    let command_row = (0..screen.area.height)
        .find(|row| {
            (0..screen.area.width)
                .map(|column| screen[(column, *row)].symbol())
                .collect::<String>()
                .starts_with("$ exit 3")
        })
        .expect("the command is visible");
    assert_failed_command_style(&screen, command_row);
    let failure_row = (command_row + 1..screen.area.height)
        .find(|row| {
            (0..screen.area.width)
                .map(|column| screen[(column, *row)].symbol())
                .collect::<String>()
                .contains("Command failed with exit code 3")
        })
        .expect("the failure is visible");
    assert_eq!(
        screen[(0, failure_row)].bg,
        ratatui::style::Color::Rgb(73, 30, 39)
    );
    assert_eq!(
        screen[(0, failure_row)].fg,
        ratatui::style::Color::Rgb(200, 195, 185)
    );
    for column in 0..screen.area.width {
        assert_eq!(
            screen[(column, failure_row + 1)].bg,
            ratatui::style::Color::Rgb(73, 30, 39)
        );
        assert_eq!(screen[(column, failure_row + 1)].symbol(), " ");
    }
    let messages = second_request.body["messages"]
        .as_array()
        .expect("the conversation is an array");
    let tool_result = messages
        .iter()
        .find(|message| message["role"] == "tool")
        .expect("the conversation contains the result for the tool call");
    let tool_content = tool_result["content"].as_str().expect("the result is text");
    assert!(
        tool_content.contains("Command failed with exit code 3"),
        "{tool_content}"
    );
    application
        .wait_for_screen(|screen| read_history(screen).contains("Command failed with exit code 3"))
        .await;
    application
        .wait_for_screen(|screen| read_screen(screen).contains("exit code 3"))
        .await;
}

#[tokio::test]
async fn user_aborts_running_command() {
    let (address, mut requests) = inkling_server()
        .mock_stream(
            "Inkling-2-Mini-UD-IQ3_XXS",
            &tool_scenario_stream("user_aborts_running_command", 1),
        )
        .mock_stream(
            "Inkling-2-Mini-UD-IQ3_XXS",
            &tool_scenario_stream("user_aborts_running_command", 2),
        )
        .start()
        .await;
    let home = create_home(serde_json::json!({
        "default_provider": "llama",
        "providers": {
            "llama": {
                "address": address,
                "default_model": "Inkling-2-Mini-UD-IQ3_XXS",
                "models": [
                    {
                        "name": "Inkling-2-Mini-UD-IQ3_XXS",
                        "thinking_level": "low"
                    },
                    {
                        "name": "Qwen3.8-27B-UD-IQ4_XS",
                        "thinking_level": "low"
                    }
                ]
            }
        }
    }));
    let settings =
        build_settings(home.path().to_owned(), Vec::new()).expect("the settings can be built");
    let mut application = run_test_application(settings);
    application
        .wait_for_screen(|screen| read_bottom_line(screen).contains("Inkling-2-Mini-UD-IQ3_XXS"))
        .await;
    application.send_message("Run the command sleep 30 using the bash tool.");
    receive_request_or_error(&mut requests, &mut application).await;
    wait_for_tool_process_start("sleep 30").await;
    application.press_key(KeyCode::Esc);
    application
        .wait_for_screen(|screen| read_screen(screen).contains("Request was aborted"))
        .await;
    wait_for_tool_process_death("sleep 30").await;
    application.send_message("Ignore the previous request. Say hello.");
    let second_request = receive_request_or_error(&mut requests, &mut application).await;
    let messages = second_request.body["messages"]
        .as_array()
        .expect("the conversation is an array");
    assert!(messages.iter().any(|message| message["role"] == "user"
        && message["content"] == "Run the command sleep 30 using the bash tool."));
    assert!(
        messages
            .iter()
            .all(|message| message["tool_calls"].is_null())
    );
    application
        .wait_for_screen(|screen| read_screen(screen).contains("Hello"))
        .await;
}
