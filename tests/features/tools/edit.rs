use crate::features::support::{build_app_snapshot, build_test_app};
use std::{fs, path::Path};

use super::super::support::{RecordedProvider, read_history, receive_request, send_response};

fn prepare_file(scenario: &str, file: &str, content: Option<&str>) -> std::path::PathBuf {
    let directory = Path::new("target/edit-scenarios").join(scenario);
    fs::create_dir_all(&directory).expect("the scenario directory can be created");
    let path = directory.join(file);
    if let Some(content) = content {
        fs::write(&path, content).expect("the scenario file can be written");
    } else if path.exists() {
        fs::remove_file(&path).expect("the scenario file can be removed");
    }
    path
}

fn find_diff_row(screen: &ratatui::buffer::Buffer, text: &str) -> u16 {
    (0..screen.area.height)
        .find(|row| {
            (0..screen.area.width)
                .map(|column| screen[(column, *row)].symbol())
                .collect::<String>()
                .contains(text)
        })
        .expect("the diff line is visible")
}

#[tokio::test]
async fn user_edits_file() {
    let original = "fn fibonacci(number: u32) -> u64 {\n    match number {\n        0 => 0,\n        1 => 1,\n        _ => fibonacci(number - 1) + fibonacci(number - 2),\n    }\n}\n";
    let updated = "fn fibonacci(number: u32) -> u64 {\n    let mut previous = 0;\n    let mut current = 1;\n    for _ in 0..number {\n        (previous, current) = (current, previous + current);\n    }\n    previous\n}\n";
    let path = prepare_file("user_edits_file", "fibonacci.rs", Some(original));
    let prompt = format!(
        "Use edit once on {} to replace the entire existing function:\n{original}with exactly:\n{updated}Report the result.",
        path.display()
    );
    let (address, mut requests) = RecordedProvider::build_openai()
        .with_response(include_str!(
            "../fixtures/openai/edit_file/0001.response.txt"
        ))
        .with_response(include_str!(
            "../fixtures/openai/edit_file/0002.response.txt"
        ))
        .start_paused()
        .await;
    let application_home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(application_home.path())
        .build_openai(&address)
        .write()
        .expect("the application snapshot can be written");
    let mut application = build_test_app(application_home.path())
        .with_arguments(&["--tools", "edit"])
        .run();
    application.send_message(&prompt);
    let mut request = receive_request(&mut requests).await;
    assert_eq!(
        request.body["tools"]
            .as_array()
            .expect("tools are present")
            .len(),
        1
    );
    crate::features::support::send_response(&mut request).await;
    let mut request = receive_request(&mut requests).await;
    let output = super::super::support::get_tool_output(&request, "edit")
        .as_str()
        .expect("the result is text")
        .to_owned();
    let screen = application
        .wait_for_screen(|screen| read_history(screen).contains("+ 2      let mut previous = 0;"))
        .await;
    crate::features::support::send_response(&mut request).await;
    application
        .wait_for_screen(|screen| read_history(screen).contains("Replaced the function"))
        .await;
    assert_eq!(
        fs::read_to_string(path).expect("the file can be read"),
        updated
    );
    assert!(output.contains("-    match number {"));
    assert!(output.contains("+    let mut previous = 0;"));
    assert!(read_history(&screen).contains("- 2      match number {"));
    assert!(
        read_history(&screen).contains("edit target/edit-scenarios/user_edits_file/fibonacci.rs")
    );
    let row = find_diff_row(&screen, "+ 2      let mut previous = 0;");
    let line = (0..screen.area.width)
        .map(|column| screen[(column, row)].symbol())
        .collect::<String>();
    assert_eq!(
        screen[(0, row)].fg,
        ratatui::style::Color::Rgb(87, 161, 109)
    );
    let keyword = u16::try_from(line.find("let mut").expect("the keyword is visible"))
        .expect("the keyword fits on screen");
    assert_ne!(screen[(keyword, row)].fg, screen[(keyword + 8, row)].fg);
    for (row, background) in [
        (row, ratatui::style::Color::Rgb(30, 52, 39)),
        (
            find_diff_row(&screen, "- 2      match number {"),
            ratatui::style::Color::Rgb(73, 30, 39),
        ),
        (
            find_diff_row(&screen, "  1  fn fibonacci"),
            ratatui::style::Color::Rgb(38, 34, 41),
        ),
    ] {
        for column in 0..screen.area.width {
            assert_eq!(screen[(column, row)].bg, background);
        }
    }
    application.resize_terminal(100, 24);
    let screen = application
        .wait_for_screen(|screen| {
            screen.area.width == 100
                && read_history(screen).contains("+ 2      let mut previous = 0;")
        })
        .await;
    let row = find_diff_row(&screen, "+ 2      let mut previous = 0;");
    assert_eq!(
        screen[(0, row)].fg,
        ratatui::style::Color::Rgb(87, 161, 109)
    );
    assert_ne!(screen[(keyword, row)].fg, screen[(keyword + 8, row)].fg);
}

#[tokio::test]
async fn user_edits_multiple_parts_of_file() {
    let path = prepare_file(
        "user_edits_multiple_parts_of_file",
        "greeting.txt",
        Some("Hello, world! Goodbye, world!"),
    );
    let prompt = format!(
        "Use the edit tool once on {} with two replacements: Hello to Welcome, and Goodbye to Farewell. Report the tool result.",
        path.display()
    );
    let (address, mut requests) = RecordedProvider::build_openai()
        .with_response(include_str!(
            "../fixtures/openai/edit_multiple_parts_of_file/0001.response.txt"
        ))
        .with_response(include_str!(
            "../fixtures/openai/edit_multiple_parts_of_file/0002.response.txt"
        ))
        .start_paused()
        .await;
    let application_home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(application_home.path())
        .build_openai(&address)
        .write()
        .expect("the application snapshot can be written");
    let mut application = build_test_app(application_home.path())
        .with_arguments(&["--tools", "edit"])
        .run();
    application.send_message(&prompt);
    let mut request = receive_request(&mut requests).await;
    assert_eq!(
        request.body["tools"]
            .as_array()
            .expect("tools are present")
            .len(),
        1
    );
    send_response(&mut request).await;
    let mut request = receive_request(&mut requests).await;
    let output = super::super::support::get_tool_output(&request, "edit")
        .as_str()
        .expect("the result is text")
        .to_owned();
    let _screen = application
        .wait_for_screen(|screen| {
            read_history(screen).contains("+ 1  Welcome, world! Farewell, world!")
        })
        .await;
    send_response(&mut request).await;
    application
        .wait_for_screen(|screen| read_history(screen).contains("Successfully edited the file"))
        .await;
    assert_eq!(
        fs::read_to_string(path).expect("the file can be read"),
        "Welcome, world! Farewell, world!"
    );
    assert!(output.contains("Welcome, world! Farewell, world!"));
}

#[tokio::test]
async fn user_edits_nonexistent_file() {
    let path = prepare_file("user_edits_nonexistent_file", "missing.txt", None);
    let prompt = format!(
        "Use the edit tool once on {} to replace Hello with Welcome. Report the tool result.",
        path.display()
    );
    let (address, mut requests) = RecordedProvider::build_openai()
        .with_response(include_str!(
            "../fixtures/openai/edit_nonexistent_file/0001.response.txt"
        ))
        .with_response(include_str!(
            "../fixtures/openai/edit_nonexistent_file/0002.response.txt"
        ))
        .start_paused()
        .await;
    let application_home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(application_home.path())
        .build_openai(&address)
        .write()
        .expect("the application snapshot can be written");
    let mut application = build_test_app(application_home.path())
        .with_arguments(&["--tools", "edit"])
        .run();
    application.send_message(&prompt);
    let mut request = receive_request(&mut requests).await;
    assert_eq!(
        request.body["tools"]
            .as_array()
            .expect("tools are present")
            .len(),
        1
    );
    send_response(&mut request).await;
    let mut request = receive_request(&mut requests).await;
    let output = super::super::support::get_tool_output(&request, "edit")
        .as_str()
        .expect("the result is text")
        .to_owned();
    let _screen = application
        .wait_for_screen(|screen| read_history(screen).contains("Could not edit"))
        .await;
    send_response(&mut request).await;
    application
        .wait_for_screen(|screen| read_history(screen).contains("No such file or directory"))
        .await;
    assert!(output.contains("Could not edit"));
}

#[tokio::test]
async fn user_edits_text_that_cannot_be_found() {
    let path = prepare_file(
        "user_edits_text_that_cannot_be_found",
        "greeting.txt",
        Some("Hello, world!"),
    );
    let prompt = format!(
        "Use the edit tool once on {} to replace Goodbye with Farewell. Report the tool result.",
        path.display()
    );
    let (address, mut requests) = RecordedProvider::build_openai()
        .with_response(include_str!(
            "../fixtures/openai/edit_text_that_cannot_be_found/0001.response.txt"
        ))
        .with_response(include_str!(
            "../fixtures/openai/edit_text_that_cannot_be_found/0002.response.txt"
        ))
        .start_paused()
        .await;
    let application_home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(application_home.path())
        .build_openai(&address)
        .write()
        .expect("the application snapshot can be written");
    let mut application = build_test_app(application_home.path())
        .with_arguments(&["--tools", "edit"])
        .run();
    application.send_message(&prompt);
    let mut request = receive_request(&mut requests).await;
    assert_eq!(
        request.body["tools"]
            .as_array()
            .expect("tools are present")
            .len(),
        1
    );
    send_response(&mut request).await;
    let mut request = receive_request(&mut requests).await;
    let output = super::super::support::get_tool_output(&request, "edit")
        .as_str()
        .expect("the result is text")
        .to_owned();
    let _screen = application
        .wait_for_screen(|screen| read_history(screen).contains("Could not find"))
        .await;
    send_response(&mut request).await;
    application
        .wait_for_screen(|screen| read_history(screen).contains("was not found"))
        .await;
    assert_eq!(
        output,
        format!(
            "Error: Could not find edits[0] in {}. Each replacement must match exactly.",
            path.display()
        )
    );
    assert_eq!(
        fs::read_to_string(path).expect("the file can be read"),
        "Hello, world!"
    );
}

#[tokio::test]
async fn user_edits_text_that_occurs_more_than_once() {
    let path = prepare_file(
        "user_edits_text_that_occurs_more_than_once",
        "greeting.txt",
        Some("Hello, world! Goodbye, world!"),
    );
    let prompt = format!(
        "Use the edit tool once on {} to replace world with Shodan. Report the tool result.",
        path.display()
    );
    let (address, mut requests) = RecordedProvider::build_openai()
        .with_response(include_str!(
            "../fixtures/openai/edit_text_that_occurs_more_than_once/0001.response.txt"
        ))
        .with_response(include_str!(
            "../fixtures/openai/edit_text_that_occurs_more_than_once/0002.response.txt"
        ))
        .start_paused()
        .await;
    let application_home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(application_home.path())
        .build_openai(&address)
        .write()
        .expect("the application snapshot can be written");
    let mut application = build_test_app(application_home.path())
        .with_arguments(&["--tools", "edit"])
        .run();
    application.send_message(&prompt);
    let mut request = receive_request(&mut requests).await;
    assert_eq!(
        request.body["tools"]
            .as_array()
            .expect("tools are present")
            .len(),
        1
    );
    send_response(&mut request).await;
    let mut request = receive_request(&mut requests).await;
    let output = super::super::support::get_tool_output(&request, "edit")
        .as_str()
        .expect("the result is text")
        .to_owned();
    let _screen = application
        .wait_for_screen(|screen| read_history(screen).contains("Found 2 occurrences of edits[0]"))
        .await;
    send_response(&mut request).await;
    application
        .wait_for_screen(|screen| read_history(screen).contains("occurs more than once"))
        .await;
    assert_eq!(
        output,
        format!(
            "Error: Found 2 occurrences of edits[0] in {}. Each replacement must match a unique region.",
            path.display()
        )
    );
    assert_eq!(
        fs::read_to_string(path).expect("the file can be read"),
        "Hello, world! Goodbye, world!"
    );
}

#[tokio::test]
async fn user_requests_overlapping_changes() {
    let path = prepare_file(
        "user_requests_overlapping_changes",
        "greeting.txt",
        Some("Hello, world!"),
    );
    let prompt = format!(
        "Use the edit tool once on {} with two replacements: Hello, world to Welcome, and world to Shodan. Report the tool result.",
        path.display()
    );
    let (address, mut requests) = RecordedProvider::build_openai()
        .with_response(include_str!(
            "../fixtures/openai/request_overlapping_changes/0001.response.txt"
        ))
        .with_response(include_str!(
            "../fixtures/openai/request_overlapping_changes/0002.response.txt"
        ))
        .start_paused()
        .await;
    let application_home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(application_home.path())
        .build_openai(&address)
        .write()
        .expect("the application snapshot can be written");
    let mut application = build_test_app(application_home.path())
        .with_arguments(&["--tools", "edit"])
        .run();
    application.send_message(&prompt);
    let mut request = receive_request(&mut requests).await;
    assert_eq!(
        request.body["tools"]
            .as_array()
            .expect("tools are present")
            .len(),
        1
    );
    send_response(&mut request).await;
    let mut request = receive_request(&mut requests).await;
    let output = super::super::support::get_tool_output(&request, "edit")
        .as_str()
        .expect("the result is text")
        .to_owned();
    let _screen = application
        .wait_for_screen(|screen| read_history(screen).contains("edits[0] and edits[1] overlap"))
        .await;
    send_response(&mut request).await;
    application
        .wait_for_screen(|screen| read_history(screen).contains("Replacement regions overlap"))
        .await;
    assert_eq!(
        output,
        format!(
            "Error: edits[0] and edits[1] overlap in {}. Merge them into one edit or target disjoint regions.",
            path.display()
        )
    );
    assert_eq!(
        fs::read_to_string(path).expect("the file can be read"),
        "Hello, world!"
    );
}

#[tokio::test]
async fn user_requests_changes_that_leave_file_unchanged() {
    let path = prepare_file(
        "user_requests_changes_that_leave_file_unchanged",
        "greeting.txt",
        Some("Hello, world!"),
    );
    let prompt = format!(
        "Use edit exactly once on {} with oldText Hello and newText Hello. Report the result and do not retry.",
        path.display()
    );
    let (address, mut requests) = RecordedProvider::build_openai()
        .with_response(include_str!(
            "../fixtures/openai/request_changes_that_leave_file_unchanged/0001.response.txt"
        ))
        .with_response(include_str!(
            "../fixtures/openai/request_changes_that_leave_file_unchanged/0002.response.txt"
        ))
        .start_paused()
        .await;
    let application_home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(application_home.path())
        .build_openai(&address)
        .write()
        .expect("the application snapshot can be written");
    let mut application = build_test_app(application_home.path())
        .with_arguments(&["--tools", "edit"])
        .run();
    application.send_message(&prompt);
    let mut request = receive_request(&mut requests).await;
    assert_eq!(
        request.body["tools"]
            .as_array()
            .expect("tools are present")
            .len(),
        1
    );
    send_response(&mut request).await;
    let mut request = receive_request(&mut requests).await;
    let output = super::super::support::get_tool_output(&request, "edit")
        .as_str()
        .expect("the result is text")
        .to_owned();
    let _screen = application
        .wait_for_screen(|screen| read_history(screen).contains("No changes made"))
        .await;
    send_response(&mut request).await;
    application
        .wait_for_screen(|screen| read_history(screen).contains("The edit made no changes"))
        .await;
    assert_eq!(
        output,
        format!(
            "Error: No changes made to {}. The replacements produced identical content.",
            path.display()
        )
    );
    assert_eq!(
        fs::read_to_string(path).expect("the file can be read"),
        "Hello, world!"
    );
}

#[tokio::test]
async fn user_requests_change_alongside_invalid_change() {
    let path = prepare_file(
        "user_requests_change_alongside_invalid_change",
        "greeting.txt",
        Some("Hello, world!"),
    );
    let prompt = format!(
        "Use the edit tool once on {} with two replacements: Hello to Welcome, and Goodbye to Farewell. Report the tool result.",
        path.display()
    );
    let (address, mut requests) = RecordedProvider::build_openai()
        .with_response(include_str!(
            "../fixtures/openai/request_change_alongside_invalid_change/0001.response.txt"
        ))
        .with_response(include_str!(
            "../fixtures/openai/request_change_alongside_invalid_change/0002.response.txt"
        ))
        .start_paused()
        .await;
    let application_home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(application_home.path())
        .build_openai(&address)
        .write()
        .expect("the application snapshot can be written");
    let mut application = build_test_app(application_home.path())
        .with_arguments(&["--tools", "edit"])
        .run();
    application.send_message(&prompt);
    let mut request = receive_request(&mut requests).await;
    assert_eq!(
        request.body["tools"]
            .as_array()
            .expect("tools are present")
            .len(),
        1
    );
    send_response(&mut request).await;
    let mut request = receive_request(&mut requests).await;
    let output = super::super::support::get_tool_output(&request, "edit")
        .as_str()
        .expect("the result is text")
        .to_owned();
    let _screen = application
        .wait_for_screen(|screen| read_history(screen).contains("Could not find"))
        .await;
    send_response(&mut request).await;
    application
        .wait_for_screen(|screen| read_history(screen).contains("was not found"))
        .await;
    assert_eq!(
        output,
        format!(
            "Error: Could not find edits[1] in {}. Each replacement must match exactly.",
            path.display()
        )
    );
    assert_eq!(
        fs::read_to_string(path).expect("the file can be read"),
        "Hello, world!"
    );
}
