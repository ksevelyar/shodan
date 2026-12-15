use crate::features::support::{build_app_snapshot, build_test_app};
use crossterm::event::KeyCode;

use super::super::support::{RecordedProvider, read_screen, receive_request};

#[tokio::test]
async fn user_sees_prompt_heading_and_rounded_input() {
    let (server_address, _requests) = RecordedProvider::build_llama().start().await;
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
    let (server_address, mut requests) = RecordedProvider::build_llama()
        .with_response(include_str!(
            "../fixtures/llama/start_session_and_scroll_through_long_response/0001.response.txt"
        ))
        .with_response(include_str!(
            "../fixtures/llama/start_session_and_scroll_through_long_response/0001.response.txt"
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
    application.send_message("initial");
    let mut request = receive_request(&mut requests).await;
    application.send_message("first queued");
    application.send_message("second queued");
    application
        .wait_for_screen(|screen| {
            let history = super::super::support::read_history(screen);
            history.contains("first queued") && history.contains("second queued")
        })
        .await;
    crate::features::support::send_response(&mut request).await;
    let request = receive_request(&mut requests).await;
    let messages = request.body["input"]
        .as_array()
        .expect("messages are an array");
    assert_eq!(
        messages.last().expect("queued message exists")["content"],
        "first queued\nsecond queued"
    );
}

#[tokio::test]
async fn user_queues_input_immediately_after_submitting() {
    let (address, mut requests) = RecordedProvider::build_llama()
        .with_response(include_str!(
            "../fixtures/llama/start_session_and_scroll_through_long_response/0001.response.txt"
        ))
        .with_response(include_str!(
            "../fixtures/llama/start_session_and_scroll_through_long_response/0001.response.txt"
        ))
        .start_paused()
        .await;
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_llama(&address)
        .write()
        .expect("the application snapshot can be written");
    let mut application = build_test_app(home.path()).run();
    application.send_message("initial");
    application.send_message("follow up");
    let mut request = receive_request(&mut requests).await;
    application
        .wait_for_screen(|screen| super::super::support::read_history(screen).contains("follow up"))
        .await;
    crate::features::support::send_response(&mut request).await;
    let request = receive_request(&mut requests).await;
    let messages = request.body["input"]
        .as_array()
        .expect("messages are an array");
    assert_eq!(
        messages.last().expect("queued message exists")["content"],
        "follow up"
    );
}

#[tokio::test]
async fn user_clears_input_while_message_is_queued() {
    let (server_address, mut requests) = RecordedProvider::build_llama()
        .with_response(include_str!(
            "../fixtures/llama/start_session_and_scroll_through_long_response/0001.response.txt"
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
    application.send_message("initial");
    let _request = receive_request(&mut requests).await;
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
}

#[tokio::test]
async fn user_edits_queued_messages() {
    let (server_address, mut requests) = RecordedProvider::build_llama()
        .with_response(include_str!(
            "../fixtures/llama/start_session_and_scroll_through_long_response/0001.response.txt"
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
    application.send_message("initial");
    let _request = receive_request(&mut requests).await;
    application.send_message("first queued");
    application.send_message("second queued");
    application.enter_text("draft");
    application.press_key(KeyCode::Up);
    application
        .wait_for_screen(|screen| {
            let text = read_screen(screen);
            screen[(0, screen.area.height - 6)].symbol() == "╭"
                && text.contains("first queued")
                && text.contains("second queued")
                && text.contains("draft")
        })
        .await;
    application.press_key(KeyCode::Enter);
    application
        .wait_for_screen(|screen| {
            let history = super::super::support::read_history(screen);
            history.contains("first queued")
                && history.contains("second queued")
                && history.contains("draft")
        })
        .await;
}

#[tokio::test]
async fn user_aborts_response_with_queued_message() {
    let (server_address, mut requests) = RecordedProvider::build_llama()
        .with_response(include_str!(
            "../fixtures/llama/watch_model_thinking/0001.response.txt"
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
    application.send_message("initial");
    let _request = receive_request(&mut requests).await;
    application.send_message("follow up");
    application.enter_text("draft");
    application
        .wait_for_screen(|screen| {
            super::super::support::read_history(screen).contains("follow up")
                && read_screen(screen).contains("draft")
        })
        .await;
    application.press_key(KeyCode::Esc);
    application
        .wait_for_screen(|screen| {
            let history = super::super::support::read_history(screen);
            let text = read_screen(screen);
            !history.contains("follow up") && text.contains("follow up") && text.contains("draft")
        })
        .await;
}

#[tokio::test]
async fn user_recovers_queued_message_after_provider_failure() {
    let (address, mut requests) = RecordedProvider::build_openai()
        .with_error_response(
            axum::http::StatusCode::BAD_REQUEST,
            include_str!("../fixtures/openai/model-error.json"),
        )
        .start_paused()
        .await;
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_openai(&address)
        .write()
        .expect("the application snapshot can be written");
    let mut application = build_test_app(home.path()).run();
    application.send_message("initial");
    let mut request = receive_request(&mut requests).await;
    application.send_message("follow up");
    application.enter_text("draft");
    application
        .wait_for_screen(|screen| {
            super::super::support::read_history(screen).contains("follow up")
                && get_input_line(screen).contains("draft")
        })
        .await;
    crate::features::support::send_response(&mut request).await;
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
        Some("#!/bin/sh\n[ \"$(cat \"$1\")\" = first ] || exit 1\nprintf 'first\\nsecond  \\n\\n' > \"$1\"\n"),
        "second",
        "first\nsecond  ",
        false,
    ).await;
}

#[cfg(unix)]
#[tokio::test]
async fn user_opens_editor_without_configuring_it() {
    let (address, mut requests) = RecordedProvider::build_llama()
        .with_response(include_str!(
            "../fixtures/llama/watch_model_thinking/0001.response.txt"
        ))
        .start_paused()
        .await;
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_configuration(serde_json::json!({
            "default_provider": "llama",
            "providers": {"llama": {"address": address, "default_model": "model", "models": [{"name": "model"}]}},
            "editor": ""
        }))
        .write()
        .expect("the application snapshot can be written");
    let mut application = build_test_app(home.path()).run();
    application.enter_text("first");
    application.press_control_key('e');
    application
        .wait_for_screen(|screen| read_screen(screen).contains("EDITOR is not set"))
        .await;
    application.press_key(KeyCode::Enter);
    let request = receive_request(&mut requests).await;
    let messages = request.body["input"].as_array().expect("messages exist");
    assert_eq!(messages.last().expect("message exists")["content"], "first");
}

#[cfg(unix)]
#[tokio::test]
async fn user_encounters_editor_failure() {
    verify_editor(
        Some("#!/bin/sh\nprintf changed > \"$1\"\nexit 1\n"),
        "Editor exited unsuccessfully",
        "first",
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
    )
    .await;
}

#[cfg(unix)]
async fn verify_editor(
    editor_script: Option<&str>,
    expected_output: &str,
    expected_message: &str,
    queued: bool,
) {
    use std::os::unix::fs::PermissionsExt;

    let response = include_str!("../fixtures/llama/watch_model_thinking/0001.response.txt");
    let (address, mut requests) = RecordedProvider::build_llama()
        .with_response(response)
        .with_response(response)
        .start_paused()
        .await;
    let home = tempfile::tempdir().expect("the test home can be created");
    let editor = home.path().join("editor");
    build_app_snapshot(home.path())
        .build_configuration(serde_json::json!({
        "default_provider": "llama",
        "providers": {"llama": {"address": address, "default_model": "model", "models": [{"name": "model"}]}},
        "editor": editor
    }))
        .write()
        .expect("the application snapshot can be written");
    if let Some(script) = editor_script {
        std::fs::write(&editor, script).expect("editor is written");
        std::fs::set_permissions(&editor, std::fs::Permissions::from_mode(0o700))
            .expect("editor is executable");
    }
    let mut application = build_test_app(home.path()).run();
    let active_request = if queued {
        application.send_message("initial");
        let request = receive_request(&mut requests).await;
        application.send_message("follow up");
        Some(request)
    } else {
        None
    };
    application.enter_text("first");
    application.press_control_key('e');
    application
        .wait_for_screen(|screen| read_screen(screen).contains(expected_output))
        .await;
    if queued {
        application.press_key(KeyCode::Esc);
        application
            .wait_for_screen(|screen| read_screen(screen).contains("Request was aborted"))
            .await;
    }
    drop(active_request);
    application.press_key(KeyCode::Enter);
    let request = receive_request(&mut requests).await;
    let messages = request.body["input"].as_array().expect("messages exist");
    assert_eq!(
        messages.last().expect("message exists")["content"],
        expected_message
    );
}

#[tokio::test]
async fn user_edits_message_with_horizontal_arrow_keys() {
    let (server_address, _requests) = RecordedProvider::build_llama()
        .with_response(include_str!(
            "../fixtures/llama/watch_model_thinking/0001.response.txt"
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
    let (server_address, _requests) = RecordedProvider::build_llama()
        .with_response(include_str!(
            "../fixtures/llama/watch_model_thinking/0001.response.txt"
        ))
        .start_paused()
        .await;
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
}

#[tokio::test]
async fn user_edits_multiline_message_with_vertical_arrow_keys() {
    let (server_address, _requests) = RecordedProvider::build_llama()
        .with_response(include_str!(
            "../fixtures/llama/watch_model_thinking/0001.response.txt"
        ))
        .start_paused()
        .await;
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
}

#[tokio::test]
async fn user_edits_wrapped_message_with_vertical_arrow_keys() {
    let (server_address, _requests) = RecordedProvider::build_llama()
        .with_response(include_str!(
            "../fixtures/llama/watch_model_thinking/0001.response.txt"
        ))
        .start_paused()
        .await;
    let application_home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(application_home.path())
        .build_configuration(serde_json::json!({"default_provider": "llama", "providers": {"llama": {"address": server_address, "default_model": "model", "models": [{"name": "model"}]}}}))
        .write()
        .expect("the application snapshot can be written");
    let mut application = build_test_app(application_home.path())
        .with_terminal_size(30, 20)
        .run();
    application.enter_text(&format!("{}bbb", "a".repeat(30)));
    application.press_key(KeyCode::Up);
    application.enter_text("X");
    application.press_key(KeyCode::Down);
    application.enter_text("Y");
    application.press_key(KeyCode::Enter);
    application
        .wait_for_screen(|screen| {
            let history = super::super::support::read_history(screen);
            history.contains("aaaaaX") && history.contains("bbbY")
        })
        .await;
}

#[tokio::test]
async fn user_navigates_message_history_and_restores_draft() {
    let (server_address, mut requests) = RecordedProvider::build_llama()
        .with_response(include_str!(
            "../fixtures/llama/start_session_and_scroll_through_long_response/0001.response.txt"
        ))
        .with_response(include_str!(
            "../fixtures/llama/start_session_and_scroll_through_long_response/0001.response.txt"
        ))
        .start()
        .await;
    let application_home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(application_home.path())
        .build_configuration(serde_json::json!({"default_provider": "llama", "providers": {"llama": {"address": server_address, "default_model": "model", "models": [{"name": "model"}]}}}))
        .write()
        .expect("the application snapshot can be written");
    let mut application = build_test_app(application_home.path()).run();
    for message in ["first message", "second message"] {
        application.send_message(message);
        let _request = receive_request(&mut requests).await;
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
    let (server_address, _requests) = RecordedProvider::build_llama()
        .with_response(include_str!(
            "../fixtures/llama/watch_model_thinking/0001.response.txt"
        ))
        .start_paused()
        .await;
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
}

#[tokio::test]
async fn user_grows_and_shrinks_message_input() {
    let (server_address, _requests) = RecordedProvider::build_llama().start().await;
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
    let (server_address, _requests) = RecordedProvider::build_llama()
        .with_response(include_str!(
            "../fixtures/llama/watch_model_thinking/0001.response.txt"
        ))
        .start_paused()
        .await;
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
            "---\ndefault: true\ntools: []\nmcp_servers: []\n---\n{}",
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
        .wait_for_screen(|screen| {
            let history = super::super::support::read_history(screen);
            history.contains("line 01") && history.contains("line 12")
        })
        .await;
}
