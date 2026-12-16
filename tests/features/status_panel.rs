use super::support::{
    ASTEROIDS_PLAN_PROMPT, RecordedProvider, read_bottom_line, read_history, receive_request,
};
use crate::features::support::{build_app_snapshot, build_test_app};
use std::time::Duration;

use crossterm::event::KeyCode;

#[tokio::test]
async fn user_chats_when_context_metadata_is_unavailable() {
    let (address, mut requests) = RecordedProvider::build_llama()
        .with_response(include_str!(
            "fixtures/llama/start_session_and_scroll_through_long_response/0001.response.txt"
        ))
        .start()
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
    application.send_message("Hello");
    receive_request(&mut requests).await;
    let screen = application
        .wait_for_screen(|screen| read_bottom_line(screen).contains("↑460 ↓919 CH0%"))
        .await;
    assert!(!read_bottom_line(&screen).contains("CX"));
}

#[tokio::test]
async fn user_views_thinking_level() {
    let server_address = "http://127.0.0.1:8080";
    let application_home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(application_home.path())
        .build_configuration(serde_json::json!({
            "default_provider": "llama",
            "providers": {
                "llama": {
                    "address": server_address,
                    "default_model": "Qwen3.8-27B-UD-IQ4_XS",
                    "models": [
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
    let mut application = build_test_app(application_home.path()).run();
    application
        .wait_for_screen(|screen| {
            read_bottom_line(screen).ends_with("llama Qwen3.8-27B-UD-IQ4_XS low")
        })
        .await;
}

#[tokio::test]
async fn user_restores_session_statistics() {
    let (address, _requests) = RecordedProvider::build_llama()
        .with_response(include_str!(
            "fixtures/llama/restore_session_statistics/0001.response.txt"
        ))
        .start()
        .await;
    let home = tempfile::tempdir().expect("the test home can be created");
    let session = super::support::get_project_session_path("26-01-01_00-00-00-000.jsonl");
    super::support::build_app_snapshot(home.path())
        .build_configuration(serde_json::json!({
            "default_provider": "llama",
            "providers": {
                "llama": {
                    "address": address,
                    "default_model": "inkling2-code",
                    "models": [{"name": "inkling2-code", "thinking_level": "low"}]
                }
            }
        }))
        .build_file(
            session,
            include_str!("fixtures/llama/restore_session_statistics/session.jsonl"),
        )
        .write()
        .expect("the application snapshot can be written");
    let mut application = super::support::build_test_app(home.path())
        .with_arguments(&["--session", "0"])
        .run();
    let screen = application
        .wait_for_screen(|screen| {
            let status = read_bottom_line(screen);
            status.contains("⌛17s") && status.contains("↑19 ↓722 CH63%")
        })
        .await;
    assert!(!read_bottom_line(&screen).contains("CX"));
    application.send_message("Add one sentence about sunsets.");
    application
        .wait_for_screen(|screen| read_bottom_line(screen).contains("↑505 ↓1k CH14% CX2%/65k"))
        .await;
}

#[tokio::test]
async fn bottom_panel_stays_visible_while_scrolling() {
    let (server_address, _requests) = RecordedProvider::build_llama()
        .with_response(include_str!(
            "fixtures/llama/start_session_and_scroll_through_long_response/0001.response.txt"
        ))
        .start()
        .await;
    let application_home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(application_home.path())
        .build_configuration(serde_json::json!({
            "default_provider": "llama",
            "providers": {
                "llama": {
                    "address": server_address,
                    "default_model": "LFM3-Omni-2B-Q4_K_M",
                    "models": [
                        {
                            "name": "LFM3-Omni-2B-Q4_K_M"
                        },
                        {
                            "name": "MiniCPM5-2B-Q4_K_M"
                        }
                    ]
                }
            }
        }))
        .write()
        .expect("the application snapshot can be written");
    let mut application = build_test_app(application_home.path()).run();

    application
        .wait_for_screen(|screen| read_bottom_line(screen).contains("LFM3-Omni-2B-Q4_K_M"))
        .await;
    application.send_message(ASTEROIDS_PLAN_PROMPT);
    let screen = application
        .wait_for_screen(|screen| read_bottom_line(screen).contains("↑460 ↓919 CH0%"))
        .await;
    let status = read_bottom_line(&screen);

    application.press_key(KeyCode::PageUp);
    let scrolled_screen = application
        .wait_for_screen(|scrolled| read_history(scrolled) != read_history(&screen))
        .await;
    assert_eq!(read_bottom_line(&scrolled_screen), status);
}

#[tokio::test]
async fn user_views_response_time_on_narrow_terminal() {
    let (address, _requests) = RecordedProvider::build_llama()
        .with_response(include_str!(
            "fixtures/llama/start_session_and_scroll_through_long_response/0001.response.txt"
        ))
        .start()
        .await;
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_configuration(serde_json::json!({
            "default_provider": "llama",
            "providers": {"llama": {"address": address, "default_model": "model", "models": [{"name": "model"}]}}
        }))
        .write()
        .expect("the application snapshot can be written");
    let mut application = build_test_app(home.path()).with_terminal_size(40, 20).run();
    application.send_message("Hello");
    let screen = application
        .wait_for_screen(|screen| read_bottom_line(screen).contains("⌛0s"))
        .await;
    let status = read_bottom_line(&screen);
    assert_eq!(
        unicode_width::UnicodeWidthStr::width(
            status.split("⌛0s").next().expect("indicator is present")
        ),
        (40 - unicode_width::UnicodeWidthStr::width("⌛0s")).div_ceil(2)
    );
}

const LONG_RESPONSE: &str =
    include_str!("fixtures/llama/start_session_and_scroll_through_long_response/0001.response.txt");

#[tokio::test]
async fn user_views_response_time() {
    let (server_address, mut requests) = RecordedProvider::build_llama()
        .with_response(LONG_RESPONSE)
        .with_response(LONG_RESPONSE)
        .start_paused()
        .await;
    let application_home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(application_home.path())
        .build_llama(&server_address)
        .write()
        .expect("the application snapshot can be written");
    let mut application = build_test_app(application_home.path()).run();

    application.send_message(ASTEROIDS_PLAN_PROMPT);
    let mut request = receive_request(&mut requests).await;
    let screen = application
        .wait_for_screen(|screen| {
            read_bottom_line(screen)
                .chars()
                .any(|character| ('⠁'..='⣿').contains(&character))
        })
        .await;
    let status = read_bottom_line(&screen);
    let spinner = status
        .chars()
        .find(|character| ('⠁'..='⣿').contains(character))
        .expect("the status panel displays a spinner");
    let indicator = format!("{spinner} 0s");
    assert!(status.contains(&indicator));
    assert_eq!(
        unicode_width::UnicodeWidthStr::width(
            status
                .split(&indicator)
                .next()
                .expect("indicator is present")
        ),
        (120 - unicode_width::UnicodeWidthStr::width(indicator.as_str())).div_ceil(2)
    );
    application
        .wait_for_screen(|screen| {
            read_bottom_line(screen)
                .chars()
                .any(|character| ('⠁'..='⣿').contains(&character) && character != spinner)
        })
        .await;

    tokio::time::pause();
    tokio::time::advance(Duration::from_millis(5200)).await;
    application
        .wait_for_screen(|screen| {
            let status = read_bottom_line(screen);
            ('⠁'..='⣿').any(|spinner| {
                status.contains(&format!("{spinner} 5s"))
                    && !status.contains(&format!("5s {spinner} 5s"))
            })
        })
        .await;
    crate::features::support::send_response(&mut request).await;
    application
        .wait_for_screen(|screen| {
            read_bottom_line(screen).contains("⌛5s")
                && !read_bottom_line(screen).contains("5s ⌛5s")
        })
        .await;
    tokio::time::resume();

    application.send_message(ASTEROIDS_PLAN_PROMPT);
    let mut request = receive_request(&mut requests).await;
    tokio::time::pause();
    tokio::time::advance(Duration::from_secs(54)).await;
    application
        .wait_for_screen(|screen| {
            let status = read_bottom_line(screen);
            ('⠁'..='⣿').any(|spinner| {
                status.contains(&format!("{spinner} 54s"))
                    && !status.contains(&format!("1m {spinner}"))
            })
        })
        .await;
    tokio::time::advance(Duration::from_secs(1)).await;
    application
        .wait_for_screen(|screen| {
            let status = read_bottom_line(screen);
            ('⠁'..='⣿').any(|spinner| status.contains(&format!("1m {spinner} 55s")))
        })
        .await;
    tokio::time::advance(Duration::from_secs(17)).await;
    application
        .wait_for_screen(|screen| {
            let status = read_bottom_line(screen);
            ('⠁'..='⣿').any(|spinner| status.contains(&format!("1m {spinner} 1m12s")))
        })
        .await;
    crate::features::support::send_response(&mut request).await;
    application
        .wait_for_screen(|screen| read_bottom_line(screen).contains("1m ⌛1m12s"))
        .await;
    tokio::time::resume();
}
