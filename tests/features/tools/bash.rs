use crate::features::support::{build_app_snapshot, build_test_app};
use std::fmt::Write as _;

use super::super::support::{
    RecordedProvider, read_bottom_line, read_history, read_screen, receive_request_or_error,
    send_response,
};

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
    assert_eq!(
        screen[(0, command_row)].fg,
        ratatui::style::Color::Rgb(202, 169, 250)
    );
    assert_ne!(screen[(2, command_row)].fg, screen[(7, command_row)].fg);
}

#[tokio::test]
async fn user_reads_full_command_output() {
    let (address, mut requests) = RecordedProvider::build_openai()
        .with_response(include_str!(
            "../fixtures/read_full_command_output/openai/v1-responses/0001.response.txt"
        ))
        .with_response(include_str!(
            "../fixtures/read_full_command_output/openai/v1-responses/0002.response.txt"
        ))
        .start()
        .await;
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_openai(&address)
        .write()
        .expect("the application snapshot can be written");
    let mut application = build_test_app(home.path())
        .with_arguments(&["--tools", "bash"])
        .run();
    application.send_message("Run `for i in {1..501}; do echo out; echo err >&2; done`.");
    super::super::support::receive_request(&mut requests).await;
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
    let log = std::fs::read_to_string(log_path).expect("the full log can be read");
    assert_eq!(log, "out\nerr\n".repeat(501));
    assert_eq!(displayed, "out\nerr\n".repeat(500));
    application
        .wait_for_screen(|screen| {
            let history = read_history(screen);
            history.contains("out")
                && history.contains("err")
                && history.contains("output truncated")
                && history.contains(log_path)
        })
        .await;
    application.stop().await;
    std::fs::remove_file(log_path).expect("the log can be removed");
}

#[tokio::test]
async fn user_reads_end_of_long_command_output() {
    let (address, mut requests) = RecordedProvider::build_openai()
        .with_response(include_str!(
            "../fixtures/read_end_of_long_command_output/openai/v1-responses/0001.response.txt"
        ))
        .with_response(include_str!(
            "../fixtures/read_end_of_long_command_output/openai/v1-responses/0002.response.txt"
        ))
        .start()
        .await;
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_openai(&address)
        .write()
        .expect("the application snapshot can be written");
    let mut application = build_test_app(home.path())
        .with_arguments(&["--tools", "bash"])
        .run();
    application.send_message("Run seq 1 1001.");
    super::super::support::receive_request(&mut requests).await;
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
    for number in 1..=1001 {
        writeln!(expected_log, "{number}").expect("writing to a string succeeds");
        if number >= 2 {
            writeln!(expected_output, "{number}").expect("writing to a string succeeds");
        }
    }
    assert_eq!(displayed, expected_output);
    assert_eq!(
        std::fs::read_to_string(log_path).expect("the log can be read"),
        expected_log
    );
    application
        .wait_for_screen(|screen| {
            let history = read_history(screen);
            history.contains("1001") && history.contains("output truncated")
        })
        .await;
    application.stop().await;
    std::fs::remove_file(log_path).expect("the log can be removed");
}

#[tokio::test]
async fn user_runs_command() {
    let (address, mut requests) = RecordedProvider::build_llama()
        .with_response(include_str!(
            "../fixtures/run_command/llama/v1-chat-completions/0001.response.txt"
        ))
        .with_response(include_str!(
            "../fixtures/run_command/llama/v1-chat-completions/0002.response.txt"
        ))
        .start_paused()
        .await;
    let application_home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(application_home.path())
        .build_configuration(serde_json::json!({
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
        }))
        .write()
        .expect("the application snapshot can be written");
    let mut application = build_test_app(application_home.path())
        .with_arguments(&["--tools", "bash"])
        .run();
    application
        .wait_for_screen(|screen| read_bottom_line(screen).contains("Inkling-2-Mini-UD-IQ3_XXS"))
        .await;
    application
        .send_message("Run the command echo hello using the bash tool. Show the exact output.");
    let mut request = receive_request_or_error(&mut requests, &mut application).await;
    assert_eq!(request.body["model"], "Inkling-2-Mini-UD-IQ3_XXS");
    send_response(&mut request).await;
    application
        .wait_for_screen(|screen| read_history(screen).contains("$ echo hello"))
        .await;
    let mut second_request = receive_request_or_error(&mut requests, &mut application).await;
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
    send_response(&mut second_request).await;
    application
        .wait_for_screen(|screen| {
            let last_line = (0..screen.area.height.saturating_sub(4))
                .map(|row| {
                    (0..screen.area.width)
                        .map(|column| screen[(column, row)].symbol())
                        .collect::<String>()
                })
                .rfind(|line| !line.trim().is_empty());
            read_bottom_line(screen).contains('⌛')
                && last_line.is_some_and(|line| line.trim() == "hello")
        })
        .await;
}

#[tokio::test]
async fn user_reads_colored_output_from_failed_command() {
    let (address, mut requests) = RecordedProvider::build_llama()
        .with_response(include_str!(
            "../fixtures/is_informed_when_command_fails/llama/v1-chat-completions/0001.response.txt"
        ))
        .with_response(include_str!(
            "../fixtures/is_informed_when_command_fails/llama/v1-chat-completions/0002.response.txt"
        ))
        .start_paused()
        .await;
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_llama(&address)
        .write()
        .expect("the application snapshot can be written");
    let startup = home.path().join("bash-startup");
    std::fs::write(
        &startup,
        "exit() { printf '\\033[31mfailed\\033[m\\n'; builtin exit \"$@\"; }\n",
    )
    .expect("the shell startup file can be written");
    let process = tokio::process::Command::new(env!("CARGO_BIN_EXE_shdn"))
        .env("HOME", home.path())
        .env("BASH_ENV", &startup)
        .args(["--tools", "bash", "--prompt", "Run the command."])
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .expect("Shodan starts");
    let mut request = super::super::support::receive_request(&mut requests).await;
    crate::features::support::send_response(&mut request).await;
    let mut request = super::super::support::receive_request(&mut requests).await;
    let messages = request.body["messages"]
        .as_array()
        .expect("messages are an array");
    let result = messages
        .iter()
        .find(|message| message["role"] == "tool")
        .expect("the model receives the tool result")["content"]
        .as_str()
        .expect("the tool result is text");
    assert_eq!(
        result,
        "Error: tool failed: failed\n\nCommand failed with exit code 3"
    );
    crate::features::support::send_response(&mut request).await;
    let output = process.wait_with_output().await.expect("Shodan exits");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let mut application = build_test_app(home.path())
        .with_arguments(&["--session", "0"])
        .with_terminal_size(120, 60)
        .run();
    application
        .wait_for_screen(|screen| {
            (0..screen.area.height).any(|row| {
                let line = (0..screen.area.width)
                    .map(|column| screen[(column, row)].symbol())
                    .collect::<String>();
                line.trim_end() == "failed" && screen[(0, row)].fg == ratatui::style::Color::Red
            })
        })
        .await;
}

#[tokio::test]
async fn user_reads_colored_unicode_command_output() {
    let (address, mut requests) = RecordedProvider::build_llama()
        .with_response(include_str!(
            "../fixtures/run_command/llama/v1-chat-completions/0001.response.txt"
        ))
        .with_response(include_str!(
            "../fixtures/run_command/llama/v1-chat-completions/0002.response.txt"
        ))
        .start_paused()
        .await;
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_llama(&address)
        .write()
        .expect("the application snapshot can be written");
    let startup = home.path().join("bash-startup");
    std::fs::write(
        &startup,
        "echo() { printf '\\033[32mhello e\u{301} 👩\u{200d}💻\\033[m\\n'; }\n",
    )
    .expect("the shell startup file can be written");
    let process = tokio::process::Command::new(env!("CARGO_BIN_EXE_shdn"))
        .env("HOME", home.path())
        .env("BASH_ENV", &startup)
        .args(["--tools", "bash", "--prompt", "Run the command."])
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .expect("Shodan starts");
    let mut request = super::super::support::receive_request(&mut requests).await;
    crate::features::support::send_response(&mut request).await;
    let mut request = super::super::support::receive_request(&mut requests).await;
    let messages = request.body["messages"]
        .as_array()
        .expect("messages are an array");
    let result = messages
        .iter()
        .find(|message| message["role"] == "tool")
        .expect("the model receives the tool result")["content"]
        .as_str()
        .expect("the tool result is text");
    assert_eq!(result, "hello e\u{301} 👩\u{200d}💻\n");
    crate::features::support::send_response(&mut request).await;
    let output = process.wait_with_output().await.expect("Shodan exits");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let mut application = build_test_app(home.path())
        .with_arguments(&["--session", "0"])
        .with_terminal_size(120, 60)
        .run();
    application
        .wait_for_screen(|screen| {
            (0..screen.area.height).any(|row| {
                let line = (0..screen.area.width)
                    .map(|column| screen[(column, row)].symbol())
                    .collect::<String>();
                line.trim_end() == "hello e\u{301} 👩\u{200d}💻"
                    && screen[(0, row)].fg == ratatui::style::Color::Green
            })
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
    assert_eq!(
        screen[(0, command_row)].fg,
        ratatui::style::Color::Rgb(202, 169, 250)
    );
    for column in 2.."$ exit 3".len() {
        let column = u16::try_from(column).expect("the command fits on screen");
        assert_eq!(
            screen[(column, command_row)].fg,
            ratatui::style::Color::Rgb(200, 195, 185)
        );
    }
}

#[tokio::test]
async fn user_is_informed_when_command_fails() {
    let (address, mut requests) = RecordedProvider::build_llama()
        .with_response(include_str!(
            "../fixtures/is_informed_when_command_fails/llama/v1-chat-completions/0001.response.txt"
        ))
        .with_response(include_str!(
            "../fixtures/is_informed_when_command_fails/llama/v1-chat-completions/0002.response.txt"
        ))
        .start_paused()
        .await;
    let application_home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(application_home.path())
        .build_configuration(serde_json::json!({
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
        }))
        .write()
        .expect("the application snapshot can be written");
    let mut application = build_test_app(application_home.path())
        .with_arguments(&["--tools", "bash"])
        .run();
    application
        .wait_for_screen(|screen| read_bottom_line(screen).contains("Inkling-2-Mini-UD-IQ3_XXS"))
        .await;
    application
        .send_message("Run the command exit 3 using the bash tool and report what happened.");
    let mut request = receive_request_or_error(&mut requests, &mut application).await;
    assert_eq!(request.body["model"], "Inkling-2-Mini-UD-IQ3_XXS");
    send_response(&mut request).await;
    application
        .wait_for_screen(|screen| read_history(screen).contains("$ exit 3"))
        .await;
    let mut second_request = receive_request_or_error(&mut requests, &mut application).await;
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
    send_response(&mut second_request).await;
    application
        .wait_for_screen(|screen| read_screen(screen).contains("exit code 3"))
        .await;
}
