use crate::features::support::{build_app_snapshot, build_test_app};
use std::fs;

use super::super::support::prepare_scenario;

#[tokio::test]
async fn user_creates_file() {
    let path = prepare_scenario("write-scenarios", "user_creates_file");
    let (address, mut requests) = super::super::support::RecordedProvider::build_openai()
        .with_response(include_str!(
            "../fixtures/create_file/openai/v1-responses/0001.response.txt"
        ))
        .with_response(include_str!(
            "../fixtures/create_file/openai/v1-responses/0002.response.txt"
        ))
        .start_paused()
        .await;
    let application_home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(application_home.path())
        .build_openai(&address)
        .write()
        .expect("the application snapshot can be written");
    let mut application = build_test_app(application_home.path())
        .with_arguments(&["--tools", "write"])
        .run();
    application.send_message("Use write once to write Hello, Shodan! to target/write-scenarios/user_creates_file/notes/greeting.txt. Report the result.");
    let mut request = super::super::support::receive_request(&mut requests).await;
    super::super::support::send_response(&mut request).await;
    let mut request = super::super::support::receive_request(&mut requests).await;
    let output = super::super::support::get_tool_output(&request, "write")
        .as_str()
        .expect("the result is text")
        .to_owned();
    let _screen = application
        .wait_for_screen(|screen| {
            super::super::support::read_history(screen).contains("Hello, Shodan!")
        })
        .await;
    super::super::support::send_response(&mut request).await;
    application
        .wait_for_screen(|screen| {
            super::super::support::read_history(screen).contains("Successfully wrote")
                && super::super::support::read_bottom_line(screen).contains('⌛')
        })
        .await;
    assert_eq!(
        fs::read_to_string(path.join("notes/greeting.txt")).expect("file can be read"),
        "Hello, Shodan!"
    );
    assert!(output.contains("Successfully wrote"));
}

#[tokio::test]
async fn user_replaces_file() {
    let path = prepare_scenario("write-scenarios", "user_replaces_file");
    fs::write(path.join("greeting.txt"), "Hello, world!").expect("file can be written");
    let (address, mut requests) = super::super::support::RecordedProvider::build_openai()
        .with_response(include_str!(
            "../fixtures/replace_file/openai/v1-responses/0001.response.txt"
        ))
        .with_response(include_str!(
            "../fixtures/replace_file/openai/v1-responses/0002.response.txt"
        ))
        .start_paused()
        .await;
    let application_home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(application_home.path())
        .build_openai(&address)
        .write()
        .expect("the application snapshot can be written");
    let mut application = build_test_app(application_home.path())
        .with_arguments(&["--tools", "write"])
        .run();
    application.send_message("Use write once to write Hello, Shodan! to target/write-scenarios/user_replaces_file/greeting.txt. Report the result.");
    let mut request = super::super::support::receive_request(&mut requests).await;
    super::super::support::send_response(&mut request).await;
    let mut request = super::super::support::receive_request(&mut requests).await;
    let output = super::super::support::get_tool_output(&request, "write")
        .as_str()
        .expect("the result is text")
        .to_owned();
    let _screen = application
        .wait_for_screen(|screen| {
            super::super::support::read_history(screen).contains("Hello, Shodan!")
        })
        .await;
    super::super::support::send_response(&mut request).await;
    application
        .wait_for_screen(|screen| {
            super::super::support::read_history(screen).contains("Successfully wrote")
                && super::super::support::read_bottom_line(screen).contains('⌛')
        })
        .await;
    assert_eq!(
        fs::read_to_string(path.join("greeting.txt")).expect("file can be read"),
        "Hello, Shodan!"
    );
    assert!(output.contains("Successfully wrote"));
}

#[tokio::test]
async fn user_writes_to_invalid_path() {
    let path = prepare_scenario("write-scenarios", "user_writes_to_invalid_path");
    fs::create_dir_all(path.join("greeting.txt")).expect("directory can be created");
    let (address, mut requests) = super::super::support::RecordedProvider::build_openai()
        .with_response(include_str!(
            "../fixtures/write_to_invalid_path/openai/v1-responses/0001.response.txt"
        ))
        .with_response(include_str!(
            "../fixtures/write_to_invalid_path/openai/v1-responses/0002.response.txt"
        ))
        .start_paused()
        .await;
    let application_home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(application_home.path())
        .build_openai(&address)
        .write()
        .expect("the application snapshot can be written");
    let mut application = build_test_app(application_home.path())
        .with_arguments(&["--tools", "write"])
        .run();
    application.send_message("Use write once to write Hello, Shodan! to target/write-scenarios/user_writes_to_invalid_path/greeting.txt. Do not retry if it fails. Report the result.");
    let mut request = super::super::support::receive_request(&mut requests).await;
    crate::features::support::send_response(&mut request).await;
    let mut request = super::super::support::receive_request(&mut requests).await;
    let output = super::super::support::get_tool_output(&request, "write")
        .as_str()
        .expect("the result is text")
        .to_owned();
    let screen = application
        .wait_for_screen(|screen| {
            super::super::support::read_history(screen).contains("Is a directory")
        })
        .await;
    crate::features::support::send_response(&mut request).await;
    application
        .wait_for_screen(|screen| {
            super::super::support::read_history(screen).contains("The write")
                && super::super::support::read_bottom_line(screen).contains('⌛')
        })
        .await;
    assert!(output.contains("Is a directory"));
    let find_row = |text: &str| {
        (0..screen.area.height)
            .find(|row| {
                (0..screen.area.width)
                    .map(|column| screen[(column, *row)].symbol())
                    .collect::<String>()
                    .contains(text)
            })
            .expect("the failed tool message is visible")
    };
    let call_row =
        find_row("write target/write-scenarios/user_writes_to_invalid_path/greeting.txt");
    let result_row = find_row("Is a directory");
    for row in call_row - 1..=result_row + 1 {
        for column in 0..screen.area.width {
            assert_eq!(
                screen[(column, row)].bg,
                ratatui::style::Color::Rgb(73, 30, 39)
            );
        }
    }
    assert_eq!(
        screen[(0, call_row)].fg,
        ratatui::style::Color::Rgb(202, 169, 250)
    );
    assert_eq!(
        screen[(6, call_row)].fg,
        ratatui::style::Color::Rgb(200, 195, 185)
    );
    assert_eq!(
        screen[(0, result_row)].fg,
        ratatui::style::Color::Rgb(200, 195, 185)
    );
}

#[tokio::test]
async fn user_writes_source_file() {
    let path = prepare_scenario("write-scenarios", "user_writes_source_file");
    let (address, mut requests) = super::super::support::RecordedProvider::build_openai()
        .with_response(include_str!(
            "../fixtures/write_source_file/openai/v1-responses/0001.response.txt"
        ))
        .with_response(include_str!(
            "../fixtures/write_source_file/openai/v1-responses/0002.response.txt"
        ))
        .start_paused()
        .await;
    let application_home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(application_home.path())
        .build_openai(&address)
        .write()
        .expect("the application snapshot can be written");
    let mut application = build_test_app(application_home.path())
        .with_arguments(&["--tools", "write"])
        .run();
    application.send_message("Use write once to write fn main() {} to target/write-scenarios/user_writes_source_file/main.rs. Report the result.");
    let mut request = super::super::support::receive_request(&mut requests).await;
    crate::features::support::send_response(&mut request).await;
    let mut request = super::super::support::receive_request(&mut requests).await;
    let output = super::super::support::get_tool_output(&request, "write")
        .as_str()
        .expect("the result is text")
        .to_owned();
    let screen = application
        .wait_for_screen(|screen| {
            super::super::support::read_history(screen).contains("1  fn main()")
        })
        .await;
    crate::features::support::send_response(&mut request).await;
    application
        .wait_for_screen(|screen| {
            super::super::support::read_history(screen).contains("Successfully wrote")
                && super::super::support::read_bottom_line(screen).contains('⌛')
        })
        .await;
    assert_eq!(
        fs::read_to_string(path.join("main.rs")).expect("file can be read"),
        "fn main() {}"
    );
    assert!(output.contains("Successfully wrote"));
    let row = (0..screen.area.height)
        .find(|row| {
            (0..screen.area.width)
                .map(|column| screen[(column, *row)].symbol())
                .collect::<String>()
                .contains("1  fn main()")
        })
        .expect("written source is visible");
    let line = (0..screen.area.width)
        .map(|column| screen[(column, row)].symbol())
        .collect::<String>();
    let keyword = u16::try_from(line.find("fn main").expect("keyword is visible"))
        .expect("keyword fits on screen");
    assert_ne!(screen[(keyword, row)].fg, screen[(keyword + 3, row)].fg);
    for column in 0..screen.area.width {
        assert_eq!(
            screen[(column, row)].bg,
            ratatui::style::Color::Rgb(38, 34, 41)
        );
    }
}
