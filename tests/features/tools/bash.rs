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
                .starts_with("$ timeout=3m echo hello")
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
    assert_ne!(screen[(13, command_row)].fg, screen[(18, command_row)].fg);
}

#[tokio::test]
async fn user_reads_full_command_output() {
    let (address, mut requests) = RecordedProvider::build_openai()
        .with_response(include_str!(
            "../fixtures/openai/read_full_command_output/0001.response.txt"
        ))
        .with_response(include_str!(
            "../fixtures/openai/read_full_command_output/0002.response.txt"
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
            "../fixtures/openai/read_end_of_long_command_output/0001.response.txt"
        ))
        .with_response(include_str!(
            "../fixtures/openai/read_end_of_long_command_output/0002.response.txt"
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
            "../fixtures/llama/run_command/0001.response.txt"
        ))
        .with_response(include_str!(
            "../fixtures/llama/run_command/0002.response.txt"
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
                    "default_model": "inkling2-code",
                    "models": [
                        {
                            "name": "inkling2-code",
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
        .wait_for_screen(|screen| read_bottom_line(screen).contains("inkling2-code"))
        .await;
    application
        .send_message("Run the command echo hello using the bash tool. Show the exact output.");
    let mut request = receive_request_or_error(&mut requests, &mut application).await;
    assert_eq!(request.body["model"], "inkling2-code");
    send_response(&mut request).await;
    application
        .wait_for_screen(|screen| read_history(screen).contains("$ timeout=3m echo hello"))
        .await;
    let mut second_request = receive_request_or_error(&mut requests, &mut application).await;
    let screen = application
        .wait_for_screen(|screen| {
            (0..screen.area.height.saturating_sub(2)).any(|row| {
                let line = |row| {
                    (0..screen.area.width)
                        .map(|column| screen[(column, row)].symbol())
                        .collect::<String>()
                };
                line(row).starts_with("$ timeout=3m echo hello") && line(row + 2).trim() == "hello"
            })
        })
        .await;
    assert_command_and_result_are_visible(&screen);
    let messages = second_request.body["input"]
        .as_array()
        .expect("the conversation is an array");
    let assistant = messages
        .iter()
        .find(|message| message["type"] == "function_call")
        .expect("the model requested a tool");
    assert_eq!(assistant["name"], "bash");
    let tool_result = messages
        .iter()
        .find(|message| {
            message["type"] == "function_call_output" && message["call_id"] == assistant["call_id"]
        })
        .expect("the conversation contains the result for the tool call");
    let tool_content = tool_result["output"].as_str().expect("the result is text");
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
            "../fixtures/llama/is_informed_when_command_fails/0001.response.txt"
        ))
        .with_response(include_str!(
            "../fixtures/llama/is_informed_when_command_fails/0002.response.txt"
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
    let messages = request.body["input"]
        .as_array()
        .expect("messages are an array");
    let result = messages
        .iter()
        .find(|message| message["type"] == "function_call_output")
        .expect("the model receives the tool result")["output"]
        .as_str()
        .expect("the tool result is text");
    assert_eq!(result, "Error: failed\n\nCommand failed with exit code 3");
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
    for column in 2.."$ timeout=3m exit 3".len() {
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
            "../fixtures/llama/is_informed_when_command_fails/0001.response.txt"
        ))
        .with_response(include_str!(
            "../fixtures/llama/is_informed_when_command_fails/0002.response.txt"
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
                    "default_model": "inkling2-code",
                    "models": [
                        {
                            "name": "inkling2-code",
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
        .wait_for_screen(|screen| read_bottom_line(screen).contains("inkling2-code"))
        .await;
    application
        .send_message("Run the command exit 3 using the bash tool and report what happened.");
    let mut request = receive_request_or_error(&mut requests, &mut application).await;
    assert_eq!(request.body["model"], "inkling2-code");
    send_response(&mut request).await;
    application
        .wait_for_screen(|screen| read_history(screen).contains("$ timeout=3m exit 3"))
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
                .starts_with("$ timeout=3m exit 3")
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
    let messages = second_request.body["input"]
        .as_array()
        .expect("the conversation is an array");
    let tool_result = messages
        .iter()
        .find(|message| message["type"] == "function_call_output")
        .expect("the conversation contains the result for the tool call");
    let tool_content = tool_result["output"].as_str().expect("the result is text");
    assert!(
        tool_content.contains("Command failed with exit code 3"),
        "{tool_content}"
    );
    send_response(&mut second_request).await;
    application
        .wait_for_screen(|screen| read_screen(screen).contains("exit code 3"))
        .await;
}

#[tokio::test]
async fn user_is_informed_when_command_times_out() {
    let (address, mut provider) = RecordedProvider::build_strata()
        .with_response(include_str!("../fixtures/strata/custom/0001.response.txt"))
        .with_response(include_str!("../fixtures/strata/chat/0002.response.txt"))
        .start()
        .await;
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path()).build_configuration(serde_json::json!({
        "default_provider": "strata",
        "providers": {"strata": {"address": address, "default_model": "muse-glimmer-1.5", "models": [{"name": "muse-glimmer-1.5"}]}}
    })).write().expect("the application snapshot can be written");
    let working_directory = home.path().to_str().expect("the test path is text");
    let mut application = build_test_app(home.path())
        .with_arguments(&["--tools", "bash", "--working-directory", working_directory])
        .run();
    application.send_message("Run the command with a 3600 second timeout.");
    super::super::support::receive_request(&mut provider).await;
    let process_id =
        super::super::support::wait_for_process_id(&home.path().join("child.pid")).await;
    application
        .wait_for_screen(|screen| read_history(screen).contains("$ timeout=60m "))
        .await;
    tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    tokio::time::pause();
    tokio::time::advance(std::time::Duration::from_secs(3599)).await;
    assert!(provider.try_recv().is_err(), "the timeout has not expired");
    tokio::time::advance(std::time::Duration::from_secs(2)).await;
    let request = super::super::support::receive_request(&mut provider).await;
    let output = super::super::support::get_tool_output(&request, "bash")
        .as_str()
        .expect("output is text");
    assert!(output.contains("started"), "{output}");
    assert!(output.contains("timed out after 3600 seconds"), "{output}");
    application
        .wait_for_screen(|screen| {
            let history = read_history(screen);
            history.contains("started") && history.contains("timed out after 3600 seconds")
        })
        .await;
    super::super::support::wait_for_process_exit(process_id).await;
}

#[tokio::test]
async fn users_command_times_out_after_closing_its_output() {
    let (address, mut provider) = RecordedProvider::build_strata()
        .with_response(include_str!("../fixtures/strata/default/0001.response.txt"))
        .with_response(include_str!("../fixtures/strata/chat/0002.response.txt"))
        .start()
        .await;
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path()).build_configuration(serde_json::json!({
        "default_provider": "strata",
        "providers": {"strata": {"address": address, "default_model": "muse-glimmer-1.5", "models": [{"name": "muse-glimmer-1.5"}]}}
    })).write().expect("the application snapshot can be written");
    let working_directory = home.path().to_str().expect("the test path is text");
    let mut application = build_test_app(home.path())
        .with_arguments(&["--tools", "bash", "--working-directory", working_directory])
        .run();
    application.send_message("Run the command without a timeout.");
    super::super::support::receive_request(&mut provider).await;
    let process_id =
        super::super::support::wait_for_process_id(&home.path().join("child.pid")).await;
    tokio::time::pause();
    tokio::time::advance(std::time::Duration::from_secs(179)).await;
    assert!(
        provider.try_recv().is_err(),
        "the default timeout has not expired"
    );
    tokio::time::advance(std::time::Duration::from_secs(2)).await;
    let request = super::super::support::receive_request(&mut provider).await;
    let output = super::super::support::get_tool_output(&request, "bash")
        .as_str()
        .expect("output is text");
    assert!(output.contains("timed out after 180 seconds"), "{output}");
    application
        .wait_for_screen(|screen| read_history(screen).contains("timed out after 180 seconds"))
        .await;
    super::super::support::wait_for_process_exit(process_id).await;
}

#[tokio::test]
async fn user_is_informed_when_timeout_is_invalid() {
    let (address, mut provider) = RecordedProvider::build_strata()
        .with_response(include_str!(
            "../fixtures/strata/invalid0/0001.response.txt"
        ))
        .with_response(include_str!(
            "../fixtures/strata/invalid0/0002.response.txt"
        ))
        .with_response(include_str!(
            "../fixtures/strata/invalid3601/0001.response.txt"
        ))
        .with_response(include_str!(
            "../fixtures/strata/invalid3601/0002.response.txt"
        ))
        .start()
        .await;
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path()).build_configuration(serde_json::json!({
        "default_provider": "strata",
        "providers": {"strata": {"address": address, "default_model": "muse-glimmer-1.5", "models": [{"name": "muse-glimmer-1.5"}]}}
    })).write().expect("the application snapshot can be written");
    let working_directory = home.path().to_str().expect("the test path is text");
    let mut application = build_test_app(home.path())
        .with_arguments(&["--tools", "bash", "--working-directory", working_directory])
        .run();
    application.send_message("Run touch invalid-zero with timeout 0.");
    let request = super::super::support::receive_request(&mut provider).await;
    let tool = request.body["tools"]
        .as_array()
        .expect("tools are an array")
        .iter()
        .find(|tool| tool["name"] == "bash")
        .expect("bash is offered");
    let timeout = &tool["parameters"]["properties"]["timeout"];
    assert_eq!(timeout["minimum"], 1);
    assert_eq!(timeout["default"], 180);
    assert_eq!(timeout["maximum"], 3600);
    assert!(
        timeout["description"]
            .as_str()
            .expect("timeout has a description")
            .contains("180")
    );
    let request = super::super::support::receive_request(&mut provider).await;
    assert!(
        super::super::support::get_tool_output(&request, "bash")
            .as_str()
            .expect("output is text")
            .contains("between 1 and 3600")
    );
    assert!(!home.path().join("invalid-zero").exists());
    application
        .wait_for_screen(|screen| {
            let history = read_history(screen);
            history.contains("bash timeout must be between 1 and 3600 seconds")
                && history.contains("tool rejected it")
        })
        .await;
    application.send_message("Run touch invalid-high with timeout 3601.");
    super::super::support::receive_request(&mut provider).await;
    let request = super::super::support::receive_request(&mut provider).await;
    assert!(
        super::super::support::get_tool_output(&request, "bash")
            .as_str()
            .expect("output is text")
            .contains("between 1 and 3600")
    );
    assert!(!home.path().join("invalid-high").exists());
    application
        .wait_for_screen(|screen| {
            let history = read_history(screen);
            history.contains("bash timeout must be between 1 and 3600 seconds")
                && history.contains("exceeds its maximum")
        })
        .await;
}
