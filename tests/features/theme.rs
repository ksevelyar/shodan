use super::support::{
    RecordedProvider, create_home, create_openai_home, read_bottom_line, read_history,
    receive_request, run_test_application, send_response_bytes,
};
use crossterm::event::{MouseButton, MouseEventKind};
use ratatui::style::Color;
use shodan::settings::build_settings;

#[tokio::test]
async fn user_reads_conversation_with_highlighted_messages() {
    let (address, mut requests) = RecordedProvider::new().start_openai().await;
    let home = create_openai_home(&address);
    let settings = build_settings(home.path().to_owned(), Vec::new()).expect("settings are valid");
    let mut application = run_test_application(settings);
    application.send_message("Greet me");
    let request = receive_request(&mut requests).await;
    send_response_bytes(&request, include_str!("fixtures/openai/chat.txt")).await;
    application
        .wait_for_screen(|screen| read_history(screen).contains("Hello, world!"))
        .await;
    application.send_message("First line\n\nLast line");
    let request = receive_request(&mut requests).await;
    send_response_bytes(&request, include_str!("fixtures/openai/chat.txt")).await;
    let screen = application
        .wait_for_screen(|screen| read_history(screen).matches("Hello, world!").count() == 2)
        .await;
    let row_with = |text: &str| {
        (0..screen.area.height)
            .find(|&row| {
                (0..screen.area.width)
                    .map(|column| screen[(column, row)].symbol())
                    .collect::<String>()
                    .trim()
                    == text
            })
            .expect("the conversation line is visible")
    };
    let model_row = row_with("Hello, world!");
    let user_row = row_with("First line");
    assert_eq!(row_with("Last line"), user_row + 2);
    assert_eq!(model_row + 3, user_row);
    assert_eq!(screen[(0, user_row + 5)].symbol(), "H");
    assert_eq!(screen[(0, user_row + 5)].fg, Color::Rgb(200, 195, 185));
    assert_eq!(screen[(0, model_row)].fg, Color::Rgb(200, 195, 185));
    assert_eq!(screen[(0, user_row)].fg, Color::Rgb(200, 195, 185));
    for column in 0..screen.area.width {
        for row in user_row - 1..=user_row + 3 {
            assert_eq!(screen[(column, row)].bg, Color::Rgb(38, 34, 41));
            if row == user_row - 1 || row == user_row + 3 {
                assert_eq!(screen[(column, row)].symbol(), " ");
            }
        }
        for row in [user_row - 2, user_row + 4] {
            assert_eq!(screen[(column, row)].symbol(), " ");
            assert_eq!(screen[(column, row)].bg, Color::Rgb(27, 22, 31));
        }
    }
}

#[tokio::test]
async fn user_composes_message() {
    let home = create_home(serde_json::json!({
        "default_provider": "llama",
        "providers": {"llama": {"address": "http://127.0.0.1:8080", "default_model": "model", "models": [{"name": "model"}]}}
    }));
    let settings = build_settings(home.path().to_owned(), Vec::new()).expect("settings are valid");
    let mut application = run_test_application(settings);
    let screen = application
        .wait_for_screen(|screen| read_bottom_line(screen).contains("llama model"))
        .await;
    assert_eq!(screen[(0, 0)].fg, Color::Rgb(94, 107, 133));
    assert_eq!(screen[(3, 0)].fg, Color::Rgb(129, 124, 134));
    assert_eq!(screen[(0, 0)].bg, Color::Rgb(27, 22, 31));
    assert_eq!(
        screen[(0, screen.area.height - 1)].fg,
        Color::Rgb(129, 124, 134)
    );
    assert_eq!(
        screen[(0, screen.area.height - 1)].bg,
        Color::Rgb(27, 22, 31)
    );
    assert_eq!(screen[(0, 1)].symbol(), " ");
    assert_eq!(screen[(0, 2)].bg, Color::Rgb(38, 34, 41));
    let bottom_row = screen.area.height - 1;
    application.scroll_mouse(MouseEventKind::Down(MouseButton::Left), 0, bottom_row);
    application.scroll_mouse(MouseEventKind::Drag(MouseButton::Left), 3, bottom_row);
    application.scroll_mouse(MouseEventKind::Up(MouseButton::Left), 3, bottom_row);
    application
        .wait_for_screen(|screen| {
            screen[(0, bottom_row)].bg == Color::Rgb(213, 170, 42)
                && screen[(0, bottom_row)].fg == Color::Rgb(27, 22, 31)
        })
        .await;
    assert_eq!(
        screen[(0, screen.area.height - 4)].fg,
        Color::Rgb(94, 107, 133)
    );
    application.send_message("# Hello\nPlain");
    let screen = application
        .wait_for_screen(|screen| read_history(screen).contains("Hello"))
        .await;
    let heading_cell = screen
        .content()
        .iter()
        .find(|cell| cell.symbol() == "H")
        .expect("the user message heading is visible");
    let body_cell = screen
        .content()
        .iter()
        .find(|cell| cell.symbol() == "P")
        .expect("the user message body is visible");
    assert_eq!(heading_cell.bg, Color::Rgb(38, 34, 41));
    assert_eq!(heading_cell.fg, Color::Rgb(213, 170, 42));
    assert_eq!(body_cell.fg, Color::Rgb(200, 195, 185));
}
