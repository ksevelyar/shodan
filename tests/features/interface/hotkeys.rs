use std::fmt::Write;

use crossterm::event::{KeyCode, KeyModifiers};
use ratatui::{buffer::Buffer, style::Color};

use crate::features::support::{
    RecordedProvider, build_app_snapshot, build_test_app, read_history, read_screen,
    receive_request, send_response,
};

#[tokio::test]
async fn user_reads_hotkeys() {
    let (address, _requests) = RecordedProvider::build_llama().start().await;
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_configuration(serde_json::json!({
            "default_provider": "llama",
            "providers": {"llama": {"address": address, "default_model": "model", "models": [{"name": "model", "hotkey": "ctrl+1"}]}}
        }))
        .build_file(".shodan/system-prompts/blender.md", "---\nhotkey: alt+b\ntools: []\nmcp_servers: []\n---\nBlender\n")
        .write()
        .expect("the application snapshot can be written");
    let mut application = build_test_app(home.path())
        .with_terminal_size(100, 60)
        .run();
    application.enter_text("draft");
    application
        .wait_for_screen(|screen| read_screen(screen).contains("draft"))
        .await;
    application.press_control_key('h');
    let screen = application
        .wait_for_screen(|screen| {
            let text = read_screen(screen);
            text.contains("Builtin")
                && text.contains("Prompts")
                && text.contains("Models")
                && text.contains("Ctrl+H")
                && text.contains("Toggle help (press to close this screen)")
                && text.contains("Alt+B")
                && text.contains("Switch to the blender.md system prompt")
                && text.contains("Insert handoff template")
                && text.contains("Ctrl+1")
                && text.contains("llama/model")
        })
        .await;
    assert_help_layout(&screen);
    let text = read_screen(&screen);
    for key in [
        "Backspace",
        "Ctrl+C",
        "Ctrl+E",
        "Ctrl+End",
        "Ctrl+H",
        "Ctrl+L",
        "Ctrl+R",
        "Ctrl+S",
        "Ctrl+Space",
        "Down",
        "Enter",
        "Escape",
        "Left",
        "Page Down",
        "Page Up",
        "Right",
        "Shift+Enter",
        "Tab",
        "Up",
    ] {
        assert!(text.contains(key), "help includes {key}");
    }
    application.press_key(KeyCode::Esc);
    application.press_control_key('z');
    application.press_control_key('h');
    application
        .wait_for_screen(|screen| {
            read_screen(screen).contains("draft")
                && !read_screen(screen).contains("Toggle help (press to close this screen)")
        })
        .await;
}

fn assert_help_layout(screen: &Buffer) {
    let rows = (0..screen.area.height)
        .map(|row| {
            (0..screen.area.width)
                .map(|column| screen[(column, row)].symbol())
                .collect::<String>()
        })
        .collect::<Vec<_>>();
    for heading in ["Builtin", "Prompts", "Models"] {
        let row = rows
            .iter()
            .position(|line| line.contains(heading))
            .expect("the section heading is visible");
        assert!(
            rows[row + 1].contains("Hotkey"),
            "the table follows {heading}"
        );
    }
    let builtin = rows
        .iter()
        .position(|line| line.contains("Builtin"))
        .expect("the Builtin heading is visible");
    assert!(
        rows[builtin + 3].contains("Ctrl+H"),
        "Ctrl+H is the first builtin"
    );
    for key in ["Ctrl+H", "Alt+B", "Ctrl+1"] {
        let row = rows
            .iter()
            .position(|line| line.trim_start().starts_with(key))
            .expect("the hotkey is visible");
        let column = rows[row].find(key).expect("the hotkey has a position");
        for offset in 0..key.len() {
            let x = u16::try_from(column + offset).expect("the column fits on screen");
            let y = u16::try_from(row).expect("the row fits on screen");
            assert_eq!(screen[(x, y)].fg, Color::Cyan, "{key} is cyan");
        }
    }
}

#[tokio::test]
async fn user_selects_prompt_from_hotkey_help() {
    let (address, _requests) = RecordedProvider::build_llama().start().await;
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_configuration(serde_json::json!({
            "default_provider": "llama",
            "providers": {"llama": {"address": address, "default_model": "model", "models": [{"name": "model"}]}}
        }))
        .build_file(".shodan/system-prompts/blender.md", "---\nhotkey: alt+b\ntools: []\nmcp_servers: []\n---\nBlender\n")
        .write()
        .expect("the application snapshot can be written");
    let mut application = build_test_app(home.path())
        .with_terminal_size(100, 60)
        .run();
    application.enter_text("draft");
    application
        .wait_for_screen(|screen| read_screen(screen).contains("draft"))
        .await;
    application.press_control_key('h');
    application
        .wait_for_screen(|screen| {
            read_screen(screen).contains("Toggle help (press to close this screen)")
        })
        .await;
    application.press_modified_key('b', KeyModifiers::ALT);
    application
        .wait_for_screen(|screen| {
            read_screen(screen).starts_with("╰─ blender ") && read_screen(screen).contains("draft")
        })
        .await;
}

#[tokio::test]
async fn user_scrolls_long_hotkey_table() {
    let (address, mut requests) = RecordedProvider::build_llama()
        .with_response(include_str!(
            "../fixtures/watch_model_thinking/llama/v1-responses/0001.response.txt"
        ))
        .start_paused()
        .await;
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_configuration(serde_json::json!({
            "default_provider": "llama",
            "providers": {"llama": {"address": address, "default_model": "model", "models": [{"name": "model"}]}}
        }))
        .write()
        .expect("the application snapshot can be written");
    let mut application = build_test_app(home.path()).with_terminal_size(80, 14).run();
    let lines = (0..40).fold(String::new(), |mut lines, number| {
        writeln!(lines, "line {number:02}").expect("writing to a string succeeds");
        lines
    });
    application.paste_text(&lines);
    application.press_key(KeyCode::Enter);
    let _request = receive_request(&mut requests).await;
    application
        .wait_for_screen(|screen| read_history(screen).contains("line 39"))
        .await;
    application.press_key(KeyCode::PageUp);
    let history = read_history(
        &application
            .wait_for_screen(|screen| read_history(screen).contains("line 30"))
            .await,
    );
    application.press_control_key('h');
    application
        .wait_for_screen(|screen| read_screen(screen).contains("Builtin"))
        .await;
    for _ in 0..5 {
        application.press_key(KeyCode::PageDown);
    }
    application
        .wait_for_screen(|screen| read_screen(screen).contains("Models"))
        .await;
    application.press_control_key('h');
    application
        .wait_for_screen(|screen| read_history(screen) == history)
        .await;
}

#[cfg(unix)]
#[tokio::test]
async fn user_uses_help_and_backspace_in_terminal() {
    use std::io::{Read, Write as _};

    let (address, mut requests) = RecordedProvider::build_llama()
        .with_response(include_str!(
            "../fixtures/watch_model_thinking/llama/v1-responses/0001.response.txt"
        ))
        .start_paused()
        .await;
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_configuration(serde_json::json!({
            "default_provider": "llama",
            "providers": {"llama": {"address": address, "default_model": "model", "models": [{"name": "model"}]}}
        }))
        .write()
        .expect("the application snapshot can be written");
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
    super::input::wait_for_terminal_output(&mut receiver, &mut output, b"\x1b[>1u").await;
    writer
        .write_all(b"draft\x7f\r")
        .expect("user edits and submits draft");
    writer.flush().expect("terminal input is sent");
    let request = receive_request(&mut requests).await;
    let messages = request.body["input"]
        .as_array()
        .expect("messages are present");
    assert_eq!(messages.last().expect("draft exists")["content"], "draf");
    output.clear();
    writer.write_all(b"\x08").expect("user opens help");
    writer.flush().expect("terminal input is sent");
    super::input::wait_for_terminal_output(
        &mut receiver,
        &mut output,
        b"Toggle help (press to close this screen)",
    )
    .await;
    writer
        .write_all(b"\x08\x03")
        .expect("user closes help and exits");
    writer.flush().expect("terminal input is sent");
    assert!(process.wait().expect("Shodan exits").success());
}

#[tokio::test]
async fn user_receives_response_while_reading_help() {
    let (address, mut requests) = RecordedProvider::build_llama()
        .with_response(include_str!(
            "../fixtures/watch_model_thinking/llama/v1-responses/0001.response.txt"
        ))
        .start_paused()
        .await;
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_configuration(serde_json::json!({
            "default_provider": "llama",
            "providers": {"llama": {"address": address, "default_model": "model", "models": [{"name": "model"}]}}
        }))
        .write()
        .expect("the application snapshot can be written");
    let mut application = build_test_app(home.path())
        .with_terminal_size(100, 60)
        .run();
    application.send_message("test message");
    let mut request = receive_request(&mut requests).await;
    application.press_control_key('h');
    application
        .wait_for_screen(|screen| {
            read_screen(screen).contains("Toggle help (press to close this screen)")
        })
        .await;
    send_response(&mut request).await;
    let screen = application.wait_for_next_frame().await;
    assert!(read_screen(&screen).contains("Toggle help (press to close this screen)"));
    application.press_control_key('h');
    application
        .wait_for_screen(|screen| read_history(screen).contains("Hello!"))
        .await;
}
