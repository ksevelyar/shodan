mod validation;

use crate::features::support::{build_app_snapshot, build_test_app};
use crossterm::event::{KeyCode, KeyModifiers};
use ratatui::style::{Color, Modifier};
use std::{
    io::{Read, Write},
    path::Path,
};

use super::support::{
    BLENDER_TOOLS_TRANSCRIPT, MockedMcp, RecordedProvider, read_bottom_line, read_history,
    read_screen, receive_request,
};

struct ChildProcess(Box<dyn portable_pty::Child + Send + Sync>);

impl Drop for ChildProcess {
    fn drop(&mut self) {
        if matches!(self.0.try_wait(), Ok(None)) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
}

async fn wait_for_project_instructions(mut reader: Box<dyn Read + Send>) {
    let (sender, mut receiver) = tokio::sync::mpsc::unbounded_channel();
    std::thread::spawn(move || {
        let mut buffer = [0; 4096];
        while let Ok(size) = reader.read(&mut buffer) {
            if size == 0 || sender.send(buffer[..size].to_vec()).is_err() {
                break;
            }
        }
    });
    tokio::time::timeout(std::time::Duration::from_secs(5), async {
        let mut output = Vec::new();
        loop {
            output.extend(receiver.recv().await.expect("terminal remains open"));
            if output
                .windows(b"Workspace instructions".len())
                .any(|window| window == b"Workspace instructions")
            {
                break;
            }
        }
    })
    .await
    .expect("project instructions are visible");
}

#[tokio::test]
async fn user_starts_session_with_project_instructions() {
    let workspace =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/features/fixtures/assets/workspace");
    let (address, mut requests) = RecordedProvider::build_llama()
        .with_response(include_str!(
            "fixtures/llama/watch_model_thinking/0001.response.txt"
        ))
        .start_paused()
        .await;
    let home = tempfile::tempdir().expect("the test home can be created");
    let instructions = format!(
        "Inspect **bold** instructions {}\n\nFinal line",
        "with wrapped content ".repeat(7).trim_end()
    );
    build_app_snapshot(home.path())
        .build_configuration(serde_json::json!({
        "default_provider": "llama",
        "providers": {"llama": {"address": address, "default_model": "model", "models": [{"name": "model"}]}}
    }))
        .build_file(
            ".shodan/system-prompts/inspect.md",
            format!("---\ndefault: true\ntools: [read, grep]\nmcp_servers: []\n---\n{instructions}\n"),
        )
        .write()
        .expect("the application snapshot can be written");
    let terminal = portable_pty::native_pty_system()
        .openpty(portable_pty::PtySize {
            rows: 40,
            cols: 60,
            pixel_width: 0,
            pixel_height: 0,
        })
        .expect("the terminal opens");
    let mut command = portable_pty::CommandBuilder::new(env!("CARGO_BIN_EXE_shdn"));
    command.cwd(&workspace);
    command.env("HOME", home.path());
    command.env("TERM", "xterm-256color");
    let mut process = ChildProcess(
        terminal
            .slave
            .spawn_command(command)
            .expect("Shodan starts"),
    );
    let reader = terminal
        .master
        .try_clone_reader()
        .expect("terminal output is readable");
    let mut writer = terminal
        .master
        .take_writer()
        .expect("terminal input is writable");
    wait_for_project_instructions(reader).await;
    writer
        .write_all(b"Hello\r")
        .expect("the user sends a message");
    writer.flush().expect("terminal input is sent");
    let request = receive_request(&mut requests).await;
    assert_eq!(
        request.body["instructions"],
        format!(
            "{}\n\n## Project AGENTS.MD\n{}\n\nCurrent working directory: {}",
            instructions,
            include_str!("fixtures/assets/workspace/AGENTS.md").trim_matches('\n'),
            workspace.display()
        )
    );
    let names: Vec<_> = request.body["tools"]
        .as_array()
        .expect("tools are present")
        .iter()
        .map(|tool| tool["name"].as_str().expect("tool has a name"))
        .collect();
    assert_eq!(names, ["grep", "read"]);
    writer.write_all(&[3]).expect("the user exits");
    writer.flush().expect("terminal input is sent");
    let status = tokio::time::timeout(std::time::Duration::from_secs(5), async {
        loop {
            if let Some(status) = process.0.try_wait().expect("Shodan status is available") {
                break status;
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("Shodan exits");
    assert!(status.success());
}

#[tokio::test]
async fn user_sees_rendered_system_prompt_and_message() {
    let (address, mut requests) = RecordedProvider::build_llama()
        .with_response(include_str!(
            "fixtures/llama/watch_model_thinking/0001.response.txt"
        ))
        .start_paused()
        .await;
    let home = tempfile::tempdir().expect("the test home can be created");
    let instructions = format!(
        "Inspect **bold** instructions {}\n\nFinal line\n\nWorkspace instructions",
        "with wrapped content ".repeat(7).trim_end()
    );
    build_app_snapshot(home.path())
        .build_llama(&address)
        .build_file(
            ".shodan/system-prompts/inspect.md",
            format!(
                "---\ndefault: true\ntools: [read, grep]\nmcp_servers: []\n---\n{instructions}\n"
            ),
        )
        .write()
        .expect("the application snapshot can be written");
    let mut application = build_test_app(home.path()).with_terminal_size(60, 40).run();
    let screen = application
        .wait_for_screen(|screen| read_screen(screen).contains("Inspect bold instructions"))
        .await;
    let row_with = |text: &str| {
        (0..screen.area.height)
            .find(|&row| {
                (0..screen.area.width)
                    .map(|column| screen[(column, row)].symbol())
                    .collect::<String>()
                    .contains(text)
            })
            .expect("the system prompt line is visible")
    };
    let first_row = row_with("Inspect bold instructions");
    let instruction_row = row_with("Final line");
    let last_row = row_with("Workspace instructions");
    assert!(instruction_row > first_row + 2);
    for row in first_row - 1..=last_row {
        for column in 0..screen.area.width {
            assert_eq!(screen[(column, row)].bg, Color::Rgb(38, 34, 41));
            if row == first_row - 1 {
                assert_eq!(screen[(column, row)].symbol(), " ");
            } else if screen[(column, row)].symbol() != " " {
                assert_eq!(screen[(column, row)].fg, Color::Rgb(213, 170, 42));
            }
        }
    }
    assert!(screen[(8, first_row)].modifier.contains(Modifier::BOLD));
    application.send_message("Hello");
    let screen = application
        .wait_for_screen(|screen| read_history(screen).contains("Hello"))
        .await;
    let user_row = (0..screen.area.height)
        .find(|&row| {
            (0..screen.area.width)
                .map(|column| screen[(column, row)].symbol())
                .collect::<String>()
                .starts_with("Hello")
        })
        .expect("the user message is visible");
    for row in user_row - 1..=user_row + 1 {
        for column in 0..screen.area.width {
            assert_eq!(screen[(column, row)].bg, Color::Rgb(38, 34, 41));
        }
    }
    assert_eq!(screen[(0, user_row)].fg, Color::Rgb(200, 195, 185));
    receive_request(&mut requests).await;
}

#[tokio::test]
async fn user_starts_session_with_workspace_and_project_instructions() {
    let (address, mut requests) = RecordedProvider::build_llama()
        .with_response(include_str!(
            "fixtures/llama/start_session_and_scroll_through_long_response/0001.response.txt"
        ))
        .start_paused()
        .await;
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_configuration(serde_json::json!({
        "default_provider": "llama",
        "providers": {"llama": {"address": address, "default_model": "model", "models": [{"name": "model"}]}}
    }))
        .build_file(
            ".shodan/system-prompts/inspect.md",
            "---\ndefault: true\ntools: [read]\nmcp_servers: []\n---\nPrompt instructions\n",
        )
        .write()
        .expect("the application snapshot can be written");
    let project_directory = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/features/fixtures/assets/workspace/project");
    let process = tokio::process::Command::new(env!("CARGO_BIN_EXE_shdn"))
        .env("HOME", home.path())
        .current_dir(&project_directory)
        .args(["--prompt", "Hello"])
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .expect("Shodan starts");
    let mut request = receive_request(&mut requests).await;
    assert_eq!(
        request.body["instructions"],
        format!(
            "Prompt instructions\n\n## Project AGENTS.MD\nProject instructions\n\n## Workspace AGENTS.MD\nWorkspace instructions\n\nCurrent working directory: {}",
            project_directory.display()
        )
    );
    crate::features::support::send_response(&mut request).await;
    let output = process.wait_with_output().await.expect("Shodan exits");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[tokio::test]
async fn user_presses_unassigned_hotkey() {
    let (address, mut requests) = RecordedProvider::build_llama()
        .with_response(include_str!(
            "fixtures/llama/watch_model_thinking/0001.response.txt"
        ))
        .start_paused()
        .await;
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_configuration(serde_json::json!({
            "default_provider": "llama",
            "providers": {"llama": {"address": address, "default_model": "model", "models": [{"name": "model"}]}}
        }))
        .build_file(
            ".shodan/system-prompts/inspect.md",
            "---\ndefault: true\ntools: []\nmcp_servers: []\n---\nInspect instructions\n",
        )
        .write()
        .expect("the application snapshot can be written");
    let application = build_test_app(home.path()).run();
    application.enter_text("Draft");
    application.press_control_key('z');
    application.press_key(KeyCode::Enter);
    let request = receive_request(&mut requests).await;
    assert!(
        request.body["instructions"]
            .as_str()
            .expect("instructions are present")
            .starts_with("Inspect instructions")
    );
    assert_eq!(request.body["input"][0]["content"], "Draft");
}

#[tokio::test]
async fn user_selects_system_prompt() {
    let (address, mut requests) = RecordedProvider::build_llama()
        .with_response(include_str!(
            "fixtures/llama/watch_model_thinking/0001.response.txt"
        ))
        .start_paused()
        .await;
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_configuration(serde_json::json!({
        "default_provider": "llama",
        "providers": {"llama": {"address": address, "default_model": "model", "models": [{"name": "model"}]}}
    }))
        .build_file(
            ".shodan/system-prompts/inspect.md",
            "---\ndefault: true\ntools: [read]\nmcp_servers: []\n---\nInspect instructions\n",
        )
        .build_file(
            ".shodan/system-prompts/change.md",
            "---\nhotkey: ctrl+f\ntools: [write]\nmcp_servers: []\n---\nChange instructions\n",
        )
        .write()
        .expect("the application snapshot can be written");
    let application = build_test_app(home.path())
        .with_system_prompt("change")
        .run();
    application.send_message("Hello");
    let request = receive_request(&mut requests).await;
    assert!(
        request.body["instructions"]
            .as_str()
            .expect("instructions are present")
            .starts_with("Change instructions")
    );
    let tools = request.body["tools"].as_array().expect("tools are present");
    assert_eq!(tools.len(), 1);
    assert_eq!(tools[0]["name"], "write");
}

#[tokio::test]
async fn user_switches_system_prompts() {
    let (address, mut requests) = RecordedProvider::build_llama()
        .with_response(include_str!(
            "fixtures/llama/start_session_and_scroll_through_long_response/0001.response.txt"
        ))
        .with_response(include_str!(
            "fixtures/llama/start_session_and_scroll_through_long_response/0001.response.txt"
        ))
        .start_paused()
        .await;
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_configuration(serde_json::json!({
        "default_provider": "llama",
        "providers": {"llama": {"address": address, "default_model": "model", "models": [{"name": "model"}]}}
    }))
        .build_file(
            ".shodan/system-prompts/change.md",
            "---\nhotkey: alt+f\ntools: [write]\nmcp_servers: []\n---\nChange instructions\n",
        )
        .build_file(
            ".shodan/system-prompts/inspect.md",
            "---\ndefault: true\ntools: [read]\nmcp_servers: []\n---\nInspect instructions\n",
        )
        .write()
        .expect("the application snapshot can be written");
    let mut application = build_test_app(home.path()).run();
    application
        .wait_for_screen(|screen| read_screen(screen).starts_with("╰─ inspect "))
        .await;
    application.send_message("Hello");
    let mut request = receive_request(&mut requests).await;
    assert!(
        request.body["instructions"]
            .as_str()
            .expect("instructions are present")
            .starts_with("Inspect instructions")
    );
    crate::features::support::send_response(&mut request).await;
    application
        .wait_for_screen(|screen| read_bottom_line(screen).contains('⌛'))
        .await;
    application.enter_text("Draft");
    application.press_key(KeyCode::Tab);
    let screen = application
        .wait_for_screen(|screen| {
            read_screen(screen).starts_with("╰─ inspect ")
                && !read_history(screen).contains("Hello")
        })
        .await;
    assert!(!read_history(&screen).contains("Hello"));
    application.press_modified_key('f', KeyModifiers::ALT);
    application
        .wait_for_screen(|screen| read_screen(screen).starts_with("╰─ change "))
        .await;
    application.press_key(KeyCode::Enter);
    let mut request = receive_request(&mut requests).await;
    let messages = request.body["input"]
        .as_array()
        .expect("messages are present");
    assert_eq!(messages.len(), 1);
    assert_eq!(messages[0]["role"], "user");
    let input = messages[0]["content"].as_str().expect("input is text");
    assert!(input.ends_with("\nDraft"));
    assert!(input.len() > "\nDraft".len());
    crate::features::support::send_response(&mut request).await;
    application
        .wait_for_screen(|screen| read_bottom_line(screen).contains('⌛'))
        .await;
    application.press_key(KeyCode::Tab);
    application.wait_for_next_frame().await;
    application.press_key(KeyCode::Tab);
    let screen = application.wait_for_next_frame().await;
    assert!(read_screen(&screen).starts_with("╰─ change "));
}

#[tokio::test]
async fn user_presses_tab_in_unsaved_session() {
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_llama("http://127.0.0.1:8080")
        .build_file(
            ".shodan/system-prompts/inspect.md",
            "---\ndefault: true\ntools: [read]\nmcp_servers: []\n---\nInspect instructions\n",
        )
        .write()
        .expect("the application snapshot can be written");
    let mut application = build_test_app(home.path()).run();
    application.enter_text("Draft");
    application
        .wait_for_screen(|screen| read_screen(screen).contains("Draft"))
        .await;
    application.press_key(KeyCode::Tab);
    let screen = application.wait_for_next_frame().await;
    let screen = read_screen(&screen);
    assert!(screen.starts_with("╰─ inspect "));
    assert!(screen.contains("Draft"));
}

#[tokio::test]
async fn user_selects_prompt_from_saved_session() {
    let (address, mut requests) = RecordedProvider::build_llama()
        .with_response(include_str!(
            "fixtures/llama/start_session_and_scroll_through_long_response/0001.response.txt"
        ))
        .with_response(include_str!(
            "fixtures/llama/watch_model_thinking/0001.response.txt"
        ))
        .start_paused()
        .await;
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_configuration(serde_json::json!({
            "default_provider": "llama",
            "providers": {"llama": {"address": address, "default_model": "model", "models": [{"name": "model"}]}}
        }))
        .build_file(
            ".shodan/system-prompts/inspect.md",
            "---\ndefault: true\ntools: [read]\nmcp_servers: []\n---\nInspect instructions\n",
        )
        .build_file(
            ".shodan/system-prompts/change.md",
            "---\nhotkey: ctrl+f\ntools: [write]\nmcp_servers: []\n---\nChange instructions\n",
        )
        .write()
        .expect("the application snapshot can be written");
    let mut application = build_test_app(home.path()).run();
    application.send_message("Hello");
    let mut request = receive_request(&mut requests).await;
    crate::features::support::send_response(&mut request).await;
    application
        .wait_for_screen(|screen| read_bottom_line(screen).contains('⌛'))
        .await;
    application.enter_text("Draft");
    application.press_control_key('f');
    application
        .wait_for_screen(|screen| read_screen(screen).starts_with("╰─ change "))
        .await;
    application.press_key(KeyCode::Enter);
    let request = receive_request(&mut requests).await;
    let messages = request.body["input"].as_array().expect("messages");
    assert_eq!(messages.len(), 1);
    assert!(
        request.body["instructions"]
            .as_str()
            .expect("system message")
            .starts_with("Change instructions")
    );
    let draft = messages[0]["content"].as_str().expect("user message");
    assert!(draft.ends_with("\nDraft"));
}

#[tokio::test]
async fn user_starts_without_default_prompt() {
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_llama("http://127.0.0.1:8080")
        .build_file(
            ".shodan/system-prompts/change.md",
            "---\nhotkey: ctrl+f\ntools: [write]\nmcp_servers: []\n---\nChange instructions\n",
        )
        .write()
        .expect("snapshot");
    let mut application = build_test_app(home.path()).run();
    application
        .wait_for_screen(|screen| read_screen(screen).starts_with("╰─ blank "))
        .await;
}

#[tokio::test]
async fn user_presses_tab_during_response() {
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
    let (address, mut requests) = RecordedProvider::build_llama()
        .with_partial_response(response, [0..end, end..response.len()])
        .start_paused()
        .await;
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_configuration(serde_json::json!({
        "default_provider": "llama",
        "providers": {"llama": {"address": address, "default_model": "model", "models": [{"name": "model"}]}}
    }))
        .build_file(
            ".shodan/system-prompts/inspect.md",
            "---\ndefault: true\ntools: [read]\nmcp_servers: []\n---\nInspect instructions\n",
        )
        .build_file(
            ".shodan/system-prompts/change.md",
            "---\nhotkey: ctrl+f\ntools: [write]\nmcp_servers: []\n---\nChange instructions\n",
        )
        .write()
        .expect("the application snapshot can be written");
    let mut application = build_test_app(home.path()).run();
    application.send_message("Hello");
    let mut request = receive_request(&mut requests).await;
    crate::features::support::send_response(&mut request).await;
    application
        .wait_for_screen(|screen| read_history(screen).contains("Hello"))
        .await;
    application.press_key(KeyCode::Tab);
    application.wait_for_next_frame().await;
    crate::features::support::send_response(&mut request).await;
    let screen = application
        .wait_for_screen(|screen| read_bottom_line(screen).contains('⌛'))
        .await;
    assert!(read_screen(&screen).starts_with("╰─ inspect "));
    application.press_key(KeyCode::Tab);
    application.wait_for_next_frame().await;
    application.press_control_key('f');
    application
        .wait_for_screen(|screen| read_screen(screen).starts_with("╰─ change "))
        .await;
}

#[tokio::test]
async fn user_starts_without_prompt_files() {
    let (address, mut requests) = RecordedProvider::build_llama()
        .with_response(include_str!(
            "fixtures/llama/watch_model_thinking/0001.response.txt"
        ))
        .start_paused()
        .await;
    let application_home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(application_home.path())
        .build_configuration(serde_json::json!({
        "default_provider": "llama",
        "providers": {"llama": {"address": address, "default_model": "model", "models": [{"name": "model"}]}}
    }))
        .write()
        .expect("the application snapshot can be written");
    let mut application = build_test_app(application_home.path()).run();
    application
        .wait_for_screen(|screen| read_screen(screen).starts_with("╰─ blank "))
        .await;
    application.send_message("Hello");
    let request = receive_request(&mut requests).await;
    assert_eq!(
        request.body["instructions"],
        format!(
            "Current working directory: {}",
            std::env::current_dir()
                .expect("the current directory is accessible")
                .display()
        )
    );
    assert_eq!(request.body["tools"], serde_json::json!([]));
}

#[tokio::test]
async fn user_enables_mcp_server_for_prompt() {
    let (address, mut requests) = RecordedProvider::build_llama()
        .with_response(include_str!(
            "fixtures/llama/start_session_and_scroll_through_long_response/0001.response.txt"
        ))
        .with_response(include_str!(
            "fixtures/llama/start_session_and_scroll_through_long_response/0001.response.txt"
        ))
        .start_paused()
        .await;
    let server = MockedMcp::new(Path::new(BLENDER_TOOLS_TRANSCRIPT));
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_configuration(serde_json::json!({
        "default_provider": "llama",
        "providers": {"llama": {"address": address, "default_model": "model", "models": [{"name": "model"}]}},
        "mcp": {"blender": {"command": server.command()}}
    }))
        .write()
        .expect("the application snapshot can be written");
    let prompt_directory = home.path().join(".shodan/system-prompts");
    std::fs::create_dir_all(&prompt_directory).expect("prompt directory can be created");
    std::fs::write(
        prompt_directory.join("inspect.md"),
        "---\ndefault: true\ntools: []\nmcp_servers: [blender]\n---\nInspect the scene\n",
    )
    .expect("prompt can be written");
    std::fs::write(
        prompt_directory.join("other.md"),
        "---\nhotkey: ctrl+f\ntools: []\nmcp_servers: []\n---\nOther\n",
    )
    .expect("prompt can be written");
    let mut application = build_test_app(home.path())
        .with_terminal_size(120, 24)
        .run();
    application
        .wait_for_screen(super::support::is_mcp_status_hidden)
        .await;
    application.send_message("Hello");
    let mut request = receive_request(&mut requests).await;
    let tools = request.body["tools"].as_array().expect("tools are present");
    assert!(
        tools
            .iter()
            .any(|tool| tool["name"] == "blender_execute_blender_code")
    );
    crate::features::support::send_response(&mut request).await;
    application
        .wait_for_screen(|screen| read_bottom_line(screen).contains('⌛'))
        .await;
    application.press_control_key('f');
    application
        .wait_for_screen(|screen| read_screen(screen).starts_with("╰─ other "))
        .await;
    application.press_key(KeyCode::Enter);
    let request = receive_request(&mut requests).await;
    let tools = request.body["tools"].as_array().expect("tools are present");
    assert_eq!(tools.len(), 0);
}

#[tokio::test]
async fn user_starts_with_unavailable_mcp_server() {
    let (address, mut requests) = RecordedProvider::build_llama()
        .with_response(include_str!(
            "fixtures/llama/watch_model_thinking/0001.response.txt"
        ))
        .start_paused()
        .await;
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_configuration(serde_json::json!({
        "default_provider": "llama",
        "providers": {"llama": {"address": address, "default_model": "model", "models": [{"name": "model"}]}},
        "mcp": {"blender": {"command": ["/nonexistent/shodan-mcp-server"]}}
    }))
        .write()
        .expect("the application snapshot can be written");
    let prompt_directory = home.path().join(".shodan/system-prompts");
    std::fs::create_dir_all(&prompt_directory).expect("prompt directory can be created");
    std::fs::write(
        prompt_directory.join("inspect.md"),
        "---\ndefault: true\ntools: [read]\nmcp_servers: [blender]\n---\nInspect the scene\n",
    )
    .expect("prompt can be written");
    let mut application = build_test_app(home.path())
        .with_terminal_size(120, 24)
        .run();
    application
        .wait_for_screen(|screen| read_bottom_line(screen).contains("Tab to reconnect"))
        .await;
    application.send_message("Hello");
    application.paste_text("!");
    application
        .wait_for_screen(|screen| read_screen(screen).contains("Hello!"))
        .await;
    assert!(
        tokio::time::timeout(std::time::Duration::from_millis(100), requests.recv())
            .await
            .is_err()
    );
}

#[tokio::test]
async fn user_keeps_openai_draft_after_mcp_connection_error() {
    let (address, mut requests) = RecordedProvider::build_openai()
        .with_response(include_str!("fixtures/openai/chat.txt"))
        .start_paused()
        .await;
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_openai(&address)
        .write()
        .expect("the application snapshot can be written");
    let settings_path = home.path().join(".shodan/settings.json");
    let mut configuration: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&settings_path).expect("settings exist"))
            .expect("settings are valid");
    configuration["mcp"] = serde_json::json!({"missing": {"command": ["/nonexistent/mcp-server"]}});
    std::fs::write(
        &settings_path,
        serde_json::to_vec(&configuration).expect("settings serialize"),
    )
    .expect("settings can be written");
    let directory = home.path().join(".shodan/system-prompts");
    std::fs::create_dir_all(&directory).expect("prompt directory can be created");
    std::fs::write(
        directory.join("inspect.md"),
        "---\ndefault: true\ntools: [read]\nmcp_servers: [missing]\n---\nInspect\n",
    )
    .expect("prompt can be written");
    let mut application = build_test_app(home.path())
        .with_terminal_size(120, 24)
        .run();
    application
        .wait_for_screen(|screen| read_bottom_line(screen).contains("Tab to reconnect"))
        .await;
    application.send_message("Hello");
    application.paste_text("!");
    application
        .wait_for_screen(|screen| read_screen(screen).contains("Hello!"))
        .await;
    assert!(
        tokio::time::timeout(std::time::Duration::from_millis(100), requests.recv())
            .await
            .is_err()
    );
}

#[tokio::test]
async fn user_cannot_send_with_unavailable_mcp_servers() {
    let (address, mut requests) = RecordedProvider::build_llama()
        .with_response(include_str!(
            "fixtures/llama/start_session_and_scroll_through_long_response/0001.response.txt"
        ))
        .with_response(include_str!(
            "fixtures/llama/start_session_and_scroll_through_long_response/0001.response.txt"
        ))
        .start_paused()
        .await;
    let server = MockedMcp::new(Path::new(BLENDER_TOOLS_TRANSCRIPT));
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_configuration(serde_json::json!({
        "default_provider": "llama",
        "providers": {"llama": {"address": address, "default_model": "model", "models": [{"name": "model"}]}},
        "mcp": {
            "blender": {"command": server.command()},
            "missing_first": {"command": ["/nonexistent/first-server"]},
            "missing_second": {"command": ["/nonexistent/second-server"]}
        }
    }))
        .write()
        .expect("the application snapshot can be written");
    let directory = home.path().join(".shodan/system-prompts");
    std::fs::create_dir_all(&directory).expect("prompt directory can be created");
    std::fs::write(directory.join("inspect.md"), "---\ndefault: true\ntools: [write, read]\nmcp_servers: [blender, missing_first, missing_second]\n---\nInspect the scene\n")
        .expect("prompt can be written");
    let mut application = build_test_app(home.path())
        .with_terminal_size(160, 40)
        .run();
    application
        .wait_for_screen(|screen| read_bottom_line(screen).contains("Tab to reconnect"))
        .await;
    application.send_message("Hello");
    application.paste_text("!");
    application
        .wait_for_screen(|screen| read_screen(screen).contains("Hello!"))
        .await;
    assert!(
        tokio::time::timeout(std::time::Duration::from_millis(100), requests.recv())
            .await
            .is_err()
    );
}

#[tokio::test]
async fn user_resumes_session_after_changing_prompt() {
    let (address, mut requests) = RecordedProvider::build_llama()
        .with_response(include_str!(
            "fixtures/llama/watch_model_thinking/0001.response.txt"
        ))
        .start_paused()
        .await;
    let home = tempfile::tempdir().expect("the test home can be created");
    super::support::build_app_snapshot(home.path())
        .build_llama(&address)
        .build_file(
            super::support::get_project_session_path("26-01-01_00-00-00-000.jsonl"),
            include_str!("fixtures/llama/session-original-prompt.jsonl"),
        )
        .build_file(
            ".shodan/system-prompts/inspect.md",
            "---\ndefault: true\ntools: [write]\nmcp_servers: []\n---\nChanged instructions\n",
        )
        .write()
        .expect("the application snapshot can be written");
    let mut application = super::support::build_test_app(home.path())
        .with_arguments(&["--session", "0"])
        .run();
    application
        .wait_for_screen(|screen| read_screen(screen).starts_with("╰─ inspect "))
        .await;
    application.send_message("Continue");
    let request = receive_request(&mut requests).await;
    assert_eq!(request.body["instructions"], "Original instructions");
    let tools = request.body["tools"].as_array().expect("tools are present");
    assert_eq!(tools.len(), 1);
    assert_eq!(tools[0]["name"], "read");
}

#[tokio::test]
async fn user_starts_session_from_resumed_session_with_changed_prompt() {
    let (address, mut requests) = RecordedProvider::build_llama()
        .with_response(include_str!(
            "fixtures/llama/watch_model_thinking/0001.response.txt"
        ))
        .start_paused()
        .await;
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_llama(&address)
        .build_file(
            super::support::get_project_session_path("26-01-01_00-00-00-000.jsonl"),
            include_str!("fixtures/llama/session-original-prompt.jsonl"),
        )
        .build_file(
            ".shodan/system-prompts/inspect.md",
            "---\ndefault: true\ntools: [write]\nmcp_servers: []\n---\nChanged instructions\n",
        )
        .write()
        .expect("the application snapshot can be written");
    let mut application = build_test_app(home.path())
        .with_arguments(&["--session", "0"])
        .run();
    application
        .wait_for_screen(|screen| read_screen(screen).starts_with("╰─ inspect "))
        .await;
    application.press_key(KeyCode::Tab);
    application.wait_for_next_frame().await;
    application.send_message("Continue");
    let request = receive_request(&mut requests).await;
    assert_eq!(request.body["instructions"], "Original instructions");
    let tools = request.body["tools"].as_array().expect("tools are present");
    assert_eq!(tools.len(), 1);
    assert_eq!(tools[0]["name"], "read");
}

#[tokio::test]
async fn user_starts_with_no_enabled_tools() {
    let (address, mut requests) = RecordedProvider::build_llama()
        .with_response(include_str!(
            "fixtures/llama/watch_model_thinking/0001.response.txt"
        ))
        .start_paused()
        .await;
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_configuration(serde_json::json!({
        "default_provider": "llama",
        "providers": {"llama": {"address": address, "default_model": "model", "models": [{"name": "model"}]}}
    }))
        .build_file(
            ".shodan/system-prompts/inspect.md",
            "---\ndefault: true\ntools: []\nmcp_servers: []\n---\nInstructions\n",
        )
        .write()
        .expect("the application snapshot can be written");
    let application = build_test_app(home.path()).run();
    application.send_message("Hello");
    let request = receive_request(&mut requests).await;
    assert_eq!(request.body["tools"], serde_json::json!([]));
}

#[tokio::test]
async fn user_resumes_session_after_deleting_prompt() {
    let (address, mut requests) = RecordedProvider::build_llama()
        .with_response(include_str!(
            "fixtures/llama/watch_model_thinking/0001.response.txt"
        ))
        .start_paused()
        .await;
    let home = tempfile::tempdir().expect("the test home can be created");
    super::support::build_app_snapshot(home.path())
        .build_llama(&address)
        .build_file(
            super::support::get_project_session_path("26-01-01_00-00-00-000.jsonl"),
            include_str!("fixtures/llama/session-original-prompt.jsonl"),
        )
        .write()
        .expect("the application snapshot can be written");
    let mut application = super::support::build_test_app(home.path())
        .with_arguments(&["--session", "0"])
        .run();
    application
        .wait_for_screen(|screen| read_screen(screen).starts_with("╰─ blank "))
        .await;
    application.send_message("Continue");
    let request = receive_request(&mut requests).await;
    assert_eq!(request.body["instructions"], "Original instructions");
    let tools = request.body["tools"].as_array().expect("tools are present");
    assert_eq!(tools.len(), 1);
    assert_eq!(tools[0]["name"], "read");
}

#[tokio::test]
async fn user_resumes_session_after_removing_mcp_server() {
    let (address, _requests) = RecordedProvider::build_llama()
        .with_response(include_str!(
            "fixtures/llama/watch_model_thinking/0001.response.txt"
        ))
        .start_paused()
        .await;
    let home = tempfile::tempdir().expect("the test home can be created");
    super::support::build_app_snapshot(home.path())
        .build_llama(&address)
        .build_file(
            super::support::get_project_session_path("26-01-01_00-00-00-000.jsonl"),
            include_str!("fixtures/llama/session-without-mcp-server.jsonl"),
        )
        .write()
        .expect("the application snapshot can be written");
    let output = tokio::process::Command::new(env!("CARGO_BIN_EXE_shdn"))
        .env("HOME", home.path())
        .args(["--session", "0", "--prompt", "Continue"])
        .output()
        .await
        .expect("Shodan starts");
    assert!(!output.status.success());
    assert!(
        String::from_utf8_lossy(&output.stderr)
            .contains("Saved MCP server is not configured: blender")
    );
}

#[tokio::test]
async fn user_overrides_prompt_tools() {
    let (address, mut requests) = RecordedProvider::build_llama()
        .with_response(include_str!(
            "fixtures/llama/watch_model_thinking/0001.response.txt"
        ))
        .start_paused()
        .await;
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_configuration(serde_json::json!({
        "default_provider": "llama",
        "providers": {"llama": {"address": address, "default_model": "model", "models": [{"name": "model"}]}}
    }))
        .build_file(
            ".shodan/system-prompts/inspect.md",
            "---\ndefault: true\ntools: [write]\nmcp_servers: []\n---\nInspect\n",
        )
        .write()
        .expect("the application snapshot can be written");
    let application = build_test_app(home.path())
        .with_arguments(&["--tools", "read,grep"])
        .run();
    application.send_message("Hello");
    let request = receive_request(&mut requests).await;
    let names: Vec<_> = request.body["tools"]
        .as_array()
        .expect("tools are present")
        .iter()
        .map(|tool| tool["name"].as_str().expect("tool has a name"))
        .collect();
    assert_eq!(names, ["grep", "read"]);
}

#[tokio::test]
async fn user_disables_prompt_tools_and_servers() {
    let (address, mut requests) = RecordedProvider::build_llama()
        .with_response(include_str!(
            "fixtures/llama/watch_model_thinking/0001.response.txt"
        ))
        .start_paused()
        .await;
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_configuration(serde_json::json!({
        "default_provider": "llama",
        "providers": {"llama": {"address": address, "default_model": "model", "models": [{"name": "model"}]}},
        "mcp": {"missing": {"command": ["/nonexistent/server"]}}
    }))
        .write()
        .expect("the application snapshot can be written");
    let directory = home.path().join(".shodan/system-prompts");
    std::fs::create_dir_all(&directory).expect("prompt directory can be created");
    std::fs::write(
        directory.join("inspect.md"),
        "---\ndefault: true\ntools: [read]\nmcp_servers: [missing]\n---\nInspect\n",
    )
    .expect("prompt can be written");
    let application = build_test_app(home.path())
        .with_arguments(&["--tools", ""])
        .with_arguments(&["--mcp", ""])
        .run();
    application.send_message("Hello");
    let request = receive_request(&mut requests).await;
    assert_eq!(request.body["tools"], serde_json::json!([]));
}

#[tokio::test]
async fn user_resumes_session_with_command_line_tool_selection() {
    let (address, mut requests) = RecordedProvider::build_llama()
        .with_response(include_str!(
            "fixtures/llama/watch_model_thinking/0001.response.txt"
        ))
        .start_paused()
        .await;
    let home = tempfile::tempdir().expect("the test home can be created");
    let server = MockedMcp::new(Path::new(BLENDER_TOOLS_TRANSCRIPT));
    super::support::build_app_snapshot(home.path())
        .build_configuration(serde_json::json!({
            "default_provider": "llama",
            "providers": {"llama": {"address": address, "default_model": "model", "models": [{"name": "model"}]}},
            "mcp": {"blender": {"command": server.command()}}
        }))
        .build_file(super::support::get_project_session_path("26-01-01_00-00-00-000.jsonl"), include_str!("fixtures/llama/session-saved-tools.jsonl"))
        .build_file(".shodan/system-prompts/default.md", "---\ndefault: true\ntools: [write]\nmcp_servers: []\n---\nChanged prompt\n")
        .write()
        .expect("the application snapshot can be written");
    let mut application = super::support::build_test_app(home.path())
        .with_arguments(&["--session", "0"])
        .run();
    application
        .wait_for_screen(super::support::is_mcp_status_hidden)
        .await;
    application.send_message("Continue");
    let request = receive_request(&mut requests).await;
    let tools = request.body["tools"].as_array().expect("tools are present");
    let names: Vec<_> = tools
        .iter()
        .map(|tool| tool["name"].as_str().expect("the tool has a name"))
        .collect();
    assert_eq!(&names[..2], ["grep", "read"]);
    assert!(names[2..].iter().any(|name| name.starts_with("blender_")));
}
