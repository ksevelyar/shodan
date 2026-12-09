use crate::features::support::{build_app_snapshot, build_test_app};
use crossterm::event::KeyCode;

use super::super::support::{
    RecordedProvider, read_screen, receive_request, send_recorded_response,
};

#[tokio::test]
async fn user_sees_prompt_heading_and_rounded_input() {
    let (server_address, _requests) = RecordedProvider::new().start().await;
    let application_home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(application_home.path())
        .build_configuration(serde_json::json!({
        "default_provider": "llama",
        "providers": {"llama": {"address": server_address, "default_model": "model", "models": [{"name": "model"}]}}
    }))
        .write()
        .expect("the application snapshot can be written");
    let mut application = build_test_app(application_home.path())
        .with_terminal_size(30, 20)
        .run();
    application.enter_text("hello");
    application
        .wait_for_screen(|screen| {
            screen[(0, 0)].symbol() == "╰"
                && screen[(29, 0)].symbol() == "╯"
                && (1..29).any(|column| screen[(column, 0)].symbol() != "─")
                && screen[(0, 16)].symbol() == "╭"
                && screen[(29, 16)].symbol() == "╮"
                && screen[(1, 17)].symbol() == "h"
                && screen[(0, 18)].symbol() == "╰"
                && screen[(29, 18)].symbol() == "╯"
        })
        .await;
}

#[tokio::test]
async fn user_queues_multiple_messages_during_response() {
    let (server_address, mut requests) = RecordedProvider::new().start().await;
    let application_home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(application_home.path())
        .build_configuration(serde_json::json!({
        "default_provider": "llama",
        "providers": {"llama": {"address": server_address, "default_model": "model", "models": [{"name": "model"}]}}
    }))
        .write()
        .expect("the application snapshot can be written");
    let mut application = build_test_app(application_home.path()).run();
    application.send_message("initial");
    let request = receive_request(&mut requests).await;
    application.send_message("first queued");
    application.send_message("second queued");
    application
        .wait_for_screen(|screen| {
            let history = super::super::support::read_history(screen);
            history.contains("first queued") && history.contains("second queued")
        })
        .await;
    send_recorded_response(&request).await;
    let request = receive_request(&mut requests).await;
    let messages = request.body["messages"]
        .as_array()
        .expect("messages are an array");
    assert_eq!(
        messages.last().expect("queued message exists")["content"],
        "first queued\nsecond queued"
    );
}

#[tokio::test]
async fn user_clears_input_while_message_is_queued() {
    let (server_address, mut requests) = RecordedProvider::new().start().await;
    let application_home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(application_home.path())
        .build_configuration(serde_json::json!({
        "default_provider": "llama",
        "providers": {"llama": {"address": server_address, "default_model": "model", "models": [{"name": "model"}]}}
    }))
        .write()
        .expect("the application snapshot can be written");
    let mut application = build_test_app(application_home.path()).run();
    application.send_message("initial");
    let request = receive_request(&mut requests).await;
    application.send_message("follow up");
    application.enter_text("first draft");
    application.press_shift_enter();
    application.enter_text("second draft");
    application
        .wait_for_screen(|screen| read_screen(screen).contains("second draft"))
        .await;
    application.press_key(KeyCode::Left);
    application.press_control_key('l');
    application
        .wait_for_screen(|screen| {
            let history = super::super::support::read_history(screen);
            history.contains("follow up") && !read_screen(screen).contains("draft")
        })
        .await;
    application.send_message("replacement");
    application
        .wait_for_screen(|screen| {
            super::super::support::read_history(screen).contains("replacement")
        })
        .await;
    send_recorded_response(&request).await;
    let request = receive_request(&mut requests).await;
    let messages = request.body["messages"]
        .as_array()
        .expect("messages are an array");
    assert_eq!(
        messages.last().expect("queued message exists")["content"],
        "follow up\nreplacement"
    );
}

#[tokio::test]
async fn user_edits_queued_messages() {
    let (server_address, mut requests) = RecordedProvider::new().start().await;
    let application_home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(application_home.path())
        .build_configuration(serde_json::json!({
        "default_provider": "llama",
        "providers": {"llama": {"address": server_address, "default_model": "model", "models": [{"name": "model"}]}}
    }))
        .write()
        .expect("the application snapshot can be written");
    let mut application = build_test_app(application_home.path()).run();
    application.send_message("initial");
    let request = receive_request(&mut requests).await;
    application.send_message("first queued");
    application.send_message("second queued");
    application.enter_text("draft");
    application.press_key(KeyCode::Up);
    application.press_key(KeyCode::Enter);
    application
        .wait_for_screen(|screen| {
            let history = super::super::support::read_history(screen);
            history.contains("first queued")
                && history.contains("second queued")
                && history.contains("draft")
        })
        .await;
    send_recorded_response(&request).await;
    let request = receive_request(&mut requests).await;
    let messages = request.body["messages"]
        .as_array()
        .expect("messages are an array");
    assert_eq!(
        messages.last().expect("queued message exists")["content"],
        "first queued\nsecond queued\ndraft"
    );
}

#[tokio::test]
async fn user_aborts_response_with_queued_message() {
    let (server_address, mut requests) = RecordedProvider::new().start().await;
    let application_home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(application_home.path())
        .build_configuration(serde_json::json!({
        "default_provider": "llama",
        "providers": {"llama": {"address": server_address, "default_model": "model", "models": [{"name": "model"}]}}
    }))
        .write()
        .expect("the application snapshot can be written");
    let application = build_test_app(application_home.path()).run();
    application.send_message("initial");
    let _request = receive_request(&mut requests).await;
    application.send_message("follow up");
    application.enter_text("draft");
    application.press_key(KeyCode::Esc);
    application.press_key(KeyCode::Enter);
    let request = receive_request(&mut requests).await;
    let messages = request.body["messages"]
        .as_array()
        .expect("messages are an array");
    assert_eq!(
        messages.last().expect("message exists")["content"],
        "follow up\ndraft"
    );
}

#[tokio::test]
async fn user_recovers_queued_message_after_provider_failure() {
    let (release, wait_for_release) = tokio::sync::oneshot::channel();
    let (address, mut requests) = RecordedProvider::new()
        .with_error_response(
            axum::http::StatusCode::BAD_REQUEST,
            include_str!("../fixtures/openai/model-error.json"),
            wait_for_release,
        )
        .start_openai()
        .await;
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_openai(&address)
        .write()
        .expect("the application snapshot can be written");
    let mut application = build_test_app(home.path()).run();
    application.send_message("initial");
    let request = receive_request(&mut requests).await;
    application.send_message("follow up");
    application.enter_text("draft");
    application
        .wait_for_screen(|screen| {
            super::super::support::read_history(screen).contains("follow up")
                && get_input_line(screen).contains("draft")
        })
        .await;
    release.send(()).expect("the mock is waiting for release");
    drop(request);
    application
        .wait_for_screen(|screen| {
            let history = super::super::support::read_history(screen);
            let text = read_screen(screen);
            history.contains("Request failed")
                && !history.contains("follow up")
                && text.contains("follow up")
                && text.contains("draft")
        })
        .await;
}

#[cfg(unix)]
#[tokio::test]
async fn user_edits_input_in_external_editor() {
    verify_editor(
        Some("#!/bin/sh\n[ \"$(cat \"$1\")\" = first ] || exit 1\nprintf 'editor ready\\n'\nIFS= read -r line\n[ \"$line\" = edited ] || exit 1\nprintf 'first\\nsecond  \\n\\n' > \"$1\"\n"),
        "second",
        "first\nsecond  ",
        false,
        true,
    ).await;
}

#[cfg(unix)]
#[tokio::test]
async fn user_opens_editor_without_configuring_it() {
    verify_editor(None, "EDITOR is not set", "first", false, false).await;
}

#[cfg(unix)]
#[tokio::test]
async fn user_encounters_editor_failure() {
    verify_editor(
        Some("#!/bin/sh\nprintf changed > \"$1\"\nexit 1\n"),
        "Editor exited unsuccessfully",
        "first",
        false,
        false,
    )
    .await;
}

#[cfg(unix)]
#[tokio::test]
async fn user_edits_input_while_message_is_queued() {
    verify_editor(
        Some("#!/bin/sh\nprintf 'first\\nsecond\\n' > \"$1\"\n"),
        "second",
        "follow up\nfirst\nsecond",
        true,
        false,
    )
    .await;
}

#[cfg(unix)]
async fn verify_editor(
    editor_script: Option<&str>,
    expected_output: &str,
    expected_message: &str,
    queued: bool,
    interactive: bool,
) {
    use std::{
        io::{Read, Write},
        os::unix::fs::PermissionsExt,
    };

    let (address, mut requests) = RecordedProvider::new().start().await;
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_configuration(serde_json::json!({
        "default_provider": "llama",
        "providers": {"llama": {"address": address, "default_model": "model", "models": [{"name": "model"}]}}
    }))
        .write()
        .expect("the application snapshot can be written");
    let editor = home.path().join("editor");
    if let Some(script) = editor_script {
        std::fs::write(&editor, script).expect("editor is written");
        std::fs::set_permissions(&editor, std::fs::Permissions::from_mode(0o700))
            .expect("editor is executable");
    }
    let terminal = portable_pty::native_pty_system()
        .openpty(portable_pty::PtySize {
            rows: 24,
            cols: 120,
            pixel_width: 0,
            pixel_height: 0,
        })
        .expect("terminal opens");
    let mut command = portable_pty::CommandBuilder::new(env!("CARGO_BIN_EXE_shdn"));
    command.env("HOME", home.path());
    command.env("TERM", "xterm-256color");
    if editor_script.is_some() {
        command.env("EDITOR", &editor);
    } else {
        command.env_remove("EDITOR");
    }
    let mut process = terminal
        .slave
        .spawn_command(command)
        .expect("Shodan starts");
    let mut reader = terminal
        .master
        .try_clone_reader()
        .expect("terminal is readable");
    let mut writer = terminal.master.take_writer().expect("terminal is writable");
    let (sender, mut receiver) = tokio::sync::mpsc::unbounded_channel();
    std::thread::spawn(move || {
        let mut buffer = [0; 4096];
        while let Ok(size) = reader.read(&mut buffer) {
            if size == 0 || sender.send(buffer[..size].to_vec()).is_err() {
                break;
            }
        }
    });
    let mut output = Vec::new();
    wait_for_terminal_output(&mut receiver, &mut output, b"\x1b[>1u").await;
    let active_request = if queued {
        writer.write_all(b"initial\r").expect("user sends message");
        writer.flush().expect("terminal input is sent");
        let request = receive_request(&mut requests).await;
        writer
            .write_all(b"follow up\r")
            .expect("user queues message");
        Some(request)
    } else {
        None
    };
    writer.write_all(b"first\x05").expect("user opens editor");
    writer.flush().expect("terminal input is sent");
    if interactive {
        wait_for_terminal_output(&mut receiver, &mut output, b"editor ready").await;
        writer.write_all(b"edited\n").expect("user edits in editor");
        writer.flush().expect("terminal input is sent");
    }
    wait_for_terminal_output(&mut receiver, &mut output, expected_output.as_bytes()).await;
    if queued {
        writer.write_all(b"\x1b").expect("user aborts response");
        writer.flush().expect("terminal input is sent");
        wait_for_terminal_output(&mut receiver, &mut output, b"Request was aborted").await;
    }
    drop(active_request);
    writer.write_all(b"\r").expect("user submits message");
    writer.flush().expect("terminal input is sent");
    let request = receive_request(&mut requests).await;
    let messages = request.body["messages"]
        .as_array()
        .expect("messages are an array");
    assert_eq!(
        messages.last().expect("message exists")["content"],
        expected_message
    );
    writer.write_all(&[3]).expect("user exits");
    writer.flush().expect("terminal input is sent");
    assert!(process.wait().expect("Shodan exits").success());
}

#[cfg(unix)]
async fn wait_for_terminal_output(
    receiver: &mut tokio::sync::mpsc::UnboundedReceiver<Vec<u8>>,
    output: &mut Vec<u8>,
    expected: &[u8],
) {
    tokio::time::timeout(std::time::Duration::from_secs(5), async {
        while !output
            .windows(expected.len())
            .any(|window| window == expected)
        {
            output.extend(receiver.recv().await.expect("terminal remains open"));
        }
    })
    .await
    .unwrap_or_else(|_| {
        panic!(
            "expected terminal output: {}",
            String::from_utf8_lossy(output)
        )
    });
}

#[tokio::test]
async fn user_edits_message_with_horizontal_arrow_keys() {
    let (server_address, _requests) = RecordedProvider::new().start().await;
    let application_home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(application_home.path())
        .build_configuration(serde_json::json!({
        "default_provider": "llama",
        "providers": {"llama": {"address": server_address, "default_model": "model", "models": [{"name": "model"}]}}
    }))
        .write()
        .expect("the application snapshot can be written");
    let mut application = build_test_app(application_home.path()).run();
    application.enter_text("ac");
    application.press_key(KeyCode::Left);
    application.enter_text("b");
    application
        .wait_for_screen(|screen| read_screen(screen).contains("abc"))
        .await;
    application.press_key(KeyCode::Left);
    application.press_key(KeyCode::Backspace);
    application.press_key(KeyCode::Right);
    application.enter_text("d");
    application
        .wait_for_screen(|screen| read_screen(screen).contains("bdc"))
        .await;
    application.press_key(KeyCode::Enter);
    application
        .wait_for_screen(|screen| super::super::support::read_history(screen).contains("bdc"))
        .await;
}

#[tokio::test]
async fn user_sends_multiline_message() {
    let (server_address, mut requests) = RecordedProvider::new().start().await;
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_configuration(serde_json::json!({
        "default_provider": "llama",
        "providers": {"llama": {"address": server_address, "default_model": "model", "models": [{"name": "model"}]}}
    }))
        .write()
        .expect("the application snapshot can be written");
    let mut application = build_test_app(home.path()).run();
    application.enter_text("first");
    application.press_shift_enter();
    application.enter_text("second");
    application
        .wait_for_screen(|screen| {
            let text = read_screen(screen);
            text.contains("first") && text.contains("second")
        })
        .await;
    application.press_key(KeyCode::Enter);
    application
        .wait_for_screen(|screen| {
            let history = super::super::support::read_history(screen);
            history.contains("first") && history.contains("second")
        })
        .await;
    let request = receive_request(&mut requests).await;
    assert_eq!(request.body["messages"][1]["content"], "first\nsecond");

    #[cfg(unix)]
    verify_multiline_message_in_managed_terminal(home.path(), &mut requests).await;
}

#[cfg(unix)]
async fn verify_multiline_message_in_managed_terminal(
    home_directory: &std::path::Path,
    requests: &mut tokio::sync::mpsc::Receiver<super::super::support::CapturedRequest>,
) {
    use std::io::{Read, Write};

    let terminal = portable_pty::native_pty_system()
        .openpty(portable_pty::PtySize {
            rows: 24,
            cols: 120,
            pixel_width: 0,
            pixel_height: 0,
        })
        .expect("the feature test creates a terminal");
    let mut command = portable_pty::CommandBuilder::new(env!("CARGO_BIN_EXE_shdn"));
    command.env("HOME", home_directory);
    command.env("TERM", "xterm-256color");
    let mut process = terminal
        .slave
        .spawn_command(command)
        .expect("Shodan starts");
    let mut reader = terminal
        .master
        .try_clone_reader()
        .expect("terminal output is readable");
    let mut writer = terminal
        .master
        .take_writer()
        .expect("terminal input is writable");
    let (output_sender, mut output_receiver) = tokio::sync::mpsc::unbounded_channel();
    std::thread::spawn(move || {
        let mut buffer = [0; 4096];
        while let Ok(size) = reader.read(&mut buffer) {
            if size == 0 || output_sender.send(buffer[..size].to_vec()).is_err() {
                break;
            }
        }
    });
    let timeout = std::time::Duration::from_secs(5);
    let mut output = Vec::new();
    tokio::time::timeout(timeout, async {
        while !output.windows(5).any(|window| window == b"\x1b[>1u") {
            let bytes = output_receiver.recv().await.expect("terminal remains open");
            output.extend(bytes);
        }
    })
    .await
    .expect("Shodan enables enhanced keyboard reporting");
    writer
        .write_all(b"first\x1b[13;2usecond\r")
        .expect("the user enters a multiline message");
    writer.flush().expect("terminal input is sent");
    let request = receive_request(requests).await;
    assert_eq!(request.body["messages"][1]["content"], "first\nsecond");
    writer.write_all(&[3]).expect("the user exits");
    writer.flush().expect("terminal input is sent");
    tokio::time::timeout(timeout, async {
        while !output.windows(5).any(|window| window == b"\x1b[<1u") {
            let bytes = output_receiver
                .recv()
                .await
                .expect("terminal remains open until keyboard reporting is restored");
            output.extend(bytes);
        }
    })
    .await
    .expect("Shodan restores keyboard reporting");
    let status = process.wait().expect("Shodan exits");
    assert!(status.success());
}

#[tokio::test]
async fn user_edits_multiline_message_with_vertical_arrow_keys() {
    let (server_address, mut requests) = RecordedProvider::new().start().await;
    let application_home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(application_home.path())
        .build_configuration(serde_json::json!({"default_provider": "llama", "providers": {"llama": {"address": server_address, "default_model": "model", "models": [{"name": "model"}]}}}))
        .write()
        .expect("the application snapshot can be written");
    let mut application = build_test_app(application_home.path()).run();
    application.enter_text("first");
    application.press_shift_enter();
    application.enter_text("third");
    application.press_key(KeyCode::Up);
    application.press_shift_enter();
    application.enter_text("second");
    application.press_key(KeyCode::Down);
    application.enter_text("!");
    application
        .wait_for_screen(|screen| read_screen(screen).contains("third!"))
        .await;
    application.press_key(KeyCode::Enter);
    application
        .wait_for_screen(|screen| {
            let history = super::super::support::read_history(screen);
            history.contains("first") && history.contains("second") && history.contains("third!")
        })
        .await;
    let request = receive_request(&mut requests).await;
    assert_eq!(
        request.body["messages"][1]["content"],
        "first\nsecond\nthird!"
    );
}

#[tokio::test]
async fn user_edits_wrapped_message_with_vertical_arrow_keys() {
    let (server_address, mut requests) = RecordedProvider::new().start().await;
    let application_home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(application_home.path())
        .build_configuration(serde_json::json!({"default_provider": "llama", "providers": {"llama": {"address": server_address, "default_model": "model", "models": [{"name": "model"}]}}}))
        .write()
        .expect("the application snapshot can be written");
    let application = build_test_app(application_home.path())
        .with_terminal_size(30, 20)
        .run();
    application.enter_text(&format!("{}bbb", "a".repeat(30)));
    application.press_key(KeyCode::Up);
    application.enter_text("X");
    application.press_key(KeyCode::Down);
    application.enter_text("Y");
    application.press_key(KeyCode::Enter);
    let request = receive_request(&mut requests).await;
    let expected = format!("aaaaaX{}bbbY", "a".repeat(25));
    assert_eq!(request.body["messages"][1]["content"], expected);
}

#[tokio::test]
async fn user_navigates_message_history_and_restores_draft() {
    let (server_address, mut requests) = RecordedProvider::new().start().await;
    let application_home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(application_home.path())
        .build_configuration(serde_json::json!({"default_provider": "llama", "providers": {"llama": {"address": server_address, "default_model": "model", "models": [{"name": "model"}]}}}))
        .write()
        .expect("the application snapshot can be written");
    let mut application = build_test_app(application_home.path()).run();
    for message in ["first message", "second message"] {
        application.send_message(message);
        let request = receive_request(&mut requests).await;
        send_recorded_response(&request).await;
        application
            .wait_for_screen(|screen| read_screen(screen).contains("restart the game."))
            .await;
    }
    application.enter_text("draft");
    application.press_key(KeyCode::Up);
    application
        .wait_for_screen(|screen| get_input_line(screen).contains("second message"))
        .await;
    application.press_key(KeyCode::Up);
    application
        .wait_for_screen(|screen| get_input_line(screen).contains("first message"))
        .await;
    application.press_key(KeyCode::Down);
    application
        .wait_for_screen(|screen| get_input_line(screen).contains("second message"))
        .await;
    application.press_key(KeyCode::Down);
    application
        .wait_for_screen(|screen| get_input_line(screen).contains("draft"))
        .await;
}

fn get_input_line(screen: &ratatui::buffer::Buffer) -> String {
    let row = screen.area.height - 3;
    (0..screen.area.width)
        .map(|column| screen[(column, row)].symbol())
        .collect()
}

#[tokio::test]
async fn user_pastes_multiline_text_at_cursor() {
    let (server_address, mut requests) = RecordedProvider::new().start().await;
    let application_home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(application_home.path())
        .build_configuration(serde_json::json!({"default_provider": "llama", "providers": {"llama": {"address": server_address, "default_model": "model", "models": [{"name": "model"}]}}}))
        .write()
        .expect("the application snapshot can be written");
    let mut application = build_test_app(application_home.path()).run();
    application.enter_text("start end");
    for _ in 0..4 {
        application.press_key(KeyCode::Left);
    }
    application.paste_text("one\ntwo");
    application
        .wait_for_screen(|screen| {
            let text = read_screen(screen);
            text.contains("startone") && text.contains("two end")
        })
        .await;
    application.press_key(KeyCode::Enter);
    application
        .wait_for_screen(|screen| {
            let history = super::super::support::read_history(screen);
            history.contains("startone") && history.contains("two end")
        })
        .await;
    let request = receive_request(&mut requests).await;
    assert_eq!(request.body["messages"][1]["content"], "startone\ntwo end");
}

#[tokio::test]
async fn user_grows_and_shrinks_message_input() {
    let (server_address, _requests) = RecordedProvider::new().start().await;
    let application_home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(application_home.path())
        .build_configuration(serde_json::json!({"default_provider": "llama", "providers": {"llama": {"address": server_address, "default_model": "model", "models": [{"name": "model"}]}}}))
        .write()
        .expect("the application snapshot can be written");
    let mut application = build_test_app(application_home.path())
        .with_terminal_size(30, 20)
        .run();
    application.enter_text(&"a".repeat(29));
    application
        .wait_for_screen(|screen| {
            screen[(0, 15)].symbol() == "╭"
                && screen[(1, 16)].symbol() == "a"
                && screen[(1, 17)].symbol() == "a"
        })
        .await;
    application.press_key(KeyCode::Backspace);
    application
        .wait_for_screen(|screen| {
            screen[(0, 16)].symbol() == "╭" && screen[(1, 17)].symbol() == "a"
        })
        .await;
}

#[tokio::test]
async fn user_edits_input_beyond_height_limit() {
    let (server_address, mut requests) = RecordedProvider::new().start().await;
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_configuration(serde_json::json!({"default_provider": "llama", "providers": {"llama": {"address": server_address, "default_model": "model", "models": [{"name": "model"}]}}}))
        .write()
        .expect("the application snapshot can be written");
    let directory = home.path().join(".shodan/system-prompts");
    std::fs::create_dir_all(&directory).expect("prompt directory can be created");
    std::fs::write(
        directory.join("read.md"),
        format!(
            "---\norder: 0\ntools: []\nmcp_servers: []\n---\n{}",
            "Long instructions\n".repeat(100)
        ),
    )
    .expect("the instructions can be written");
    let mut application = build_test_app(home.path()).with_terminal_size(30, 20).run();
    application
        .wait_for_screen(|screen| read_screen(screen).contains("Long instructions"))
        .await;
    let message = (1..=12)
        .map(|number| format!("line {number:02}"))
        .collect::<Vec<_>>()
        .join("\n");
    application.paste_text(&message);
    application
        .wait_for_screen(|screen| {
            screen[(0, 7)].symbol() == "╭" && read_screen(screen).contains("line 12")
        })
        .await;
    for _ in 0..message.chars().count() {
        application.press_key(KeyCode::Left);
    }
    application
        .wait_for_screen(|screen| read_screen(screen).contains("line 01"))
        .await;
    application.press_key(KeyCode::Enter);
    application
        .wait_for_screen(|screen| read_screen(screen).contains("line 12"))
        .await;
    let request = receive_request(&mut requests).await;
    assert_eq!(request.body["messages"][1]["content"], message);
}
