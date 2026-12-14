use crate::features::support::{RecordedProvider, read_history};
use crate::features::support::{build_app_snapshot, build_test_app};
use crossterm::event::KeyCode;
use ratatui::style::Modifier;

#[tokio::test]
async fn user_reads_table_in_message() {
    let (address, _requests) = RecordedProvider::build_llama()
        .with_response(include_str!(
            "../fixtures/watch_model_thinking/llama/v1-responses/0001.response.txt"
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
    let mut application = build_test_app(application_home.path())
        .with_terminal_size(100, 40)
        .run();
    application.paste_text("| Crate | Purpose | Version |\n| --- | --- | --- |\n| **ratatui** | Terminal interface | 0.30 |\n| tokio | Asynchronous runtime | 1 |\n| serde | Serialization | 1 |");
    application.press_key(KeyCode::Enter);
    let screen = application
        .wait_for_screen(|screen| read_history(screen).contains("serde    Serialization         1"))
        .await;
    let history = read_history(&screen);
    for line in [
        "Crate    Purpose               Version",
        "───────  ────────────────────  ───────",
        "ratatui  Terminal interface    0.30",
        "tokio    Asynchronous runtime  1",
        "serde    Serialization         1",
    ] {
        assert!(history.contains(line), "missing table line: {line}");
    }
    let row = (0..screen.area.height)
        .find(|&row| {
            (0..screen.area.width)
                .map(|column| screen[(column, row)].symbol())
                .collect::<String>()
                .starts_with("ratatui")
        })
        .expect("the crate is visible");
    assert!(screen[(0, row)].modifier.contains(Modifier::BOLD));
}

#[tokio::test]
async fn user_reads_table_on_narrow_terminal() {
    let (address, _requests) = RecordedProvider::build_llama()
        .with_response(include_str!(
            "../fixtures/watch_model_thinking/llama/v1-responses/0001.response.txt"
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
    let mut application = build_test_app(application_home.path())
        .with_terminal_size(24, 40)
        .run();
    application.paste_text("| Crate | Purpose |\n| --- | --- |\n| 字 | Terminal interface |\n| tokio | Async runtime |");
    application.press_key(KeyCode::Enter);
    let screen = application
        .wait_for_screen(|screen| read_history(screen).contains("runtime"))
        .await;
    let history = read_history(&screen);
    assert!(history.contains("Terminal"));
    assert!(history.contains("interface"));
    assert!(history.contains("tokio"));
    assert!(history.contains("Async"));
    let column_of = |word: &str| {
        (0..screen.area.height)
            .flat_map(|row| (0..screen.area.width).map(move |column| (column, row)))
            .find(|&(column, row)| {
                (column..screen.area.width)
                    .map(|position| screen[(position, row)].symbol())
                    .collect::<String>()
                    .starts_with(word)
            })
            .expect("the purpose is visible")
            .0
    };
    assert_eq!(column_of("Terminal"), column_of("Async"));
}
