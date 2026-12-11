use crate::features::support::{build_app_snapshot, build_test_app};
use std::fs;

use super::super::support::{
    RecordedProvider, prepare_scenario, read_bottom_line, read_history, receive_request,
    send_response,
};
use crossterm::event::KeyCode;

#[tokio::test]
async fn user_searches_file_contents() {
    let path = prepare_scenario("search-scenarios", "user_searches_file_contents");
    fs::create_dir_all(path.join("src")).expect("directory can be created");
    let content = format!(
        "fn main() {{}}   \nfn main{}\n{}fn main{}\n{}fn main\n",
        "a".repeat(600),
        "é".repeat(400),
        "b".repeat(400),
        "c".repeat(600),
    );
    fs::write(path.join("src/main.rs"), content).expect("file can be written");
    let (address, mut requests) = super::super::support::RecordedProvider::build_openai()
        .with_response(include_str!(
            "../fixtures/search_file_contents/openai/v1-responses/0001.response.txt"
        ))
        .with_response(include_str!(
            "../fixtures/search_file_contents/openai/v1-responses/0002.response.txt"
        ))
        .start_paused()
        .await;
    let application_home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(application_home.path())
        .build_openai(&address)
        .write()
        .expect("the application snapshot can be written");
    let mut application = build_test_app(application_home.path())
        .with_arguments(&["--tools", "grep"])
        .run();
    application.send_message("Use grep once to search target/search-scenarios/user_searches_file_contents/src for fn main. Report the result.");
    let mut request = super::super::support::receive_request(&mut requests).await;
    crate::features::support::send_response(&mut request).await;
    let mut request = super::super::support::receive_request(&mut requests).await;
    let output = super::super::support::get_tool_output(&request, "grep")
        .as_str()
        .expect("the result is text")
        .to_owned();
    let _screen = application
        .wait_for_screen(|screen| {
            super::super::support::read_history(screen).contains("main.rs:4:[start")
        })
        .await;
    crate::features::support::send_response(&mut request).await;
    application
        .wait_for_screen(|screen| {
            super::super::support::read_history(screen).contains("The search")
                && super::super::support::read_bottom_line(screen).contains('⌛')
        })
        .await;
    let lines: Vec<_> = output.lines().collect();
    assert_eq!(lines.len(), 4);
    assert_eq!(lines[0], "main.rs:1:fn main() {}   ");
    for (index, line) in lines.iter().enumerate().skip(1) {
        let prefix = format!("main.rs:{}:", index + 1);
        let excerpt = line.strip_prefix(&prefix).expect("line has its location");
        assert!(excerpt.contains("fn main"));
        assert!(excerpt.chars().count() <= 500);
    }
    assert!(lines[1].ends_with("[end truncated]"));
    assert!(lines[2].contains("[start truncated]"));
    assert!(lines[2].ends_with("[end truncated]"));
    assert!(lines[3].contains("[start truncated]"));
}

#[tokio::test]
async fn user_searches_with_file_filter() {
    let path = prepare_scenario("search-scenarios", "user_searches_with_file_filter");
    fs::create_dir_all(path.join("src")).expect("directory can be created");
    fs::write(path.join("src/main.rs"), "hello\n").expect("file can be written");
    fs::write(path.join("src/notes.txt"), "hello\n").expect("file can be written");
    let (address, mut requests) = super::super::support::RecordedProvider::build_openai()
        .with_response(include_str!(
            "../fixtures/search_with_file_filter/openai/v1-responses/0001.response.txt"
        ))
        .with_response(include_str!(
            "../fixtures/search_with_file_filter/openai/v1-responses/0002.response.txt"
        ))
        .start_paused()
        .await;
    let application_home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(application_home.path())
        .build_openai(&address)
        .write()
        .expect("the application snapshot can be written");
    let mut application = build_test_app(application_home.path())
        .with_arguments(&["--tools", "grep"])
        .run();
    application.send_message("Use grep once to search target/search-scenarios/user_searches_with_file_filter/src for hello with glob *.rs. Report the result.");
    let mut request = super::super::support::receive_request(&mut requests).await;
    super::super::support::send_response(&mut request).await;
    let mut request = super::super::support::receive_request(&mut requests).await;
    let output = super::super::support::get_tool_output(&request, "grep")
        .as_str()
        .expect("the result is text")
        .to_owned();
    let _screen = application
        .wait_for_screen(|screen| {
            super::super::support::read_history(screen).contains("main.rs:1:hello")
        })
        .await;
    super::super::support::send_response(&mut request).await;
    application
        .wait_for_screen(|screen| {
            super::super::support::read_history(screen).contains("The search")
                && super::super::support::read_bottom_line(screen).contains('⌛')
        })
        .await;
    assert_eq!(output, "main.rs:1:hello");
}

#[tokio::test]
async fn user_searches_for_literal_text_without_regard_to_case() {
    let path = prepare_scenario(
        "search-scenarios",
        "user_searches_for_literal_text_without_regard_to_case",
    );
    fs::write(path.join("notes.txt"), "Version 1.0\n").expect("file can be written");
    let (address, mut requests) = super::super::support::RecordedProvider::build_openai()
        .with_response(include_str!("../fixtures/search_for_literal_text_without_regard_to_case/openai/v1-responses/0001.response.txt"))
        .with_response(include_str!("../fixtures/search_for_literal_text_without_regard_to_case/openai/v1-responses/0002.response.txt"))
        .start_paused()
        .await;
    let application_home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(application_home.path())
        .build_openai(&address)
        .write()
        .expect("the application snapshot can be written");
    let mut application = build_test_app(application_home.path())
        .with_arguments(&["--tools", "grep"])
        .run();
    application.send_message("Use grep once to search target/search-scenarios/user_searches_for_literal_text_without_regard_to_case/notes.txt for literal text version 1.0 ignoring case. Report the result.");
    let mut request = super::super::support::receive_request(&mut requests).await;
    super::super::support::send_response(&mut request).await;
    let mut request = super::super::support::receive_request(&mut requests).await;
    let output = super::super::support::get_tool_output(&request, "grep")
        .as_str()
        .expect("the result is text")
        .to_owned();
    let screen = application
        .wait_for_screen(|screen| {
            super::super::support::read_history(screen).contains("notes.txt:1:Version 1.0")
        })
        .await;
    super::super::support::send_response(&mut request).await;
    application
        .wait_for_screen(|screen| super::super::support::read_bottom_line(screen).contains('⌛'))
        .await;
    assert!(output.contains("notes.txt:1:Version 1.0"));
    let history = super::super::support::read_history(&screen);
    assert!(history.contains("grep pattern=\"version 1.0\" path=\""));
    assert!(history.contains("ignoreCase=true literal=true"));
}

#[tokio::test]
async fn user_searches_directory_with_ignored_files() {
    let path = prepare_scenario(
        "search-scenarios",
        "user_searches_directory_with_ignored_files",
    );
    fs::write(path.join(".gitignore"), "ignored.txt\n").expect("file can be written");
    fs::write(path.join(".notes"), "hello\n").expect("file can be written");
    fs::write(path.join("ignored.txt"), "hello\n").expect("file can be written");
    let (address, mut requests) = super::super::support::RecordedProvider::build_openai()
        .with_response(include_str!(
            "../fixtures/search_directory_with_ignored_files/openai/v1-responses/0001.response.txt"
        ))
        .with_response(include_str!(
            "../fixtures/search_directory_with_ignored_files/openai/v1-responses/0002.response.txt"
        ))
        .start_paused()
        .await;
    let application_home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(application_home.path())
        .build_openai(&address)
        .write()
        .expect("the application snapshot can be written");
    let mut application = build_test_app(application_home.path())
        .with_arguments(&["--tools", "grep"])
        .run();
    application.send_message("Use grep once to search target/search-scenarios/user_searches_directory_with_ignored_files for hello. Report the result.");
    let mut request = super::super::support::receive_request(&mut requests).await;
    super::super::support::send_response(&mut request).await;
    let mut request = super::super::support::receive_request(&mut requests).await;
    let output = super::super::support::get_tool_output(&request, "grep")
        .as_str()
        .expect("the result is text")
        .to_owned();
    let _screen = application
        .wait_for_screen(|screen| {
            super::super::support::read_history(screen).contains(".notes:1:hello")
        })
        .await;
    super::super::support::send_response(&mut request).await;
    application
        .wait_for_screen(|screen| {
            super::super::support::read_history(screen).contains("The search")
                && super::super::support::read_bottom_line(screen).contains('⌛')
        })
        .await;
    assert_eq!(output, ".notes:1:hello");
}

#[tokio::test]
async fn user_sees_truncated_search_results() {
    let path = prepare_scenario("search-scenarios", "user_sees_truncated_search_results");
    fs::write(path.join("notes.txt"), "match\n".repeat(101)).expect("file can be written");
    let (address, mut requests) = super::super::support::RecordedProvider::build_openai()
        .with_response(include_str!(
            "../fixtures/see_truncated_search_results/openai/v1-responses/0001.response.txt"
        ))
        .with_response(include_str!(
            "../fixtures/see_truncated_search_results/openai/v1-responses/0002.response.txt"
        ))
        .start_paused()
        .await;
    let application_home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(application_home.path())
        .build_openai(&address)
        .write()
        .expect("the application snapshot can be written");
    let mut application = build_test_app(application_home.path())
        .with_arguments(&["--tools", "grep"])
        .run();
    application.send_message("Use grep once to search target/search-scenarios/user_sees_truncated_search_results for match. Report the result.");
    let mut request = super::super::support::receive_request(&mut requests).await;
    super::super::support::send_response(&mut request).await;
    let mut request = super::super::support::receive_request(&mut requests).await;
    let output = super::super::support::get_tool_output(&request, "grep")
        .as_str()
        .expect("the result is text")
        .to_owned();
    let _screen = application
        .wait_for_screen(|screen| {
            super::super::support::read_history(screen).contains("results truncated")
        })
        .await;
    super::super::support::send_response(&mut request).await;
    application
        .wait_for_screen(|screen| {
            super::super::support::read_history(screen).contains("The search")
                && super::super::support::read_bottom_line(screen).contains('⌛')
        })
        .await;
    assert_eq!(
        output
            .lines()
            .filter(|line| line.contains(":match"))
            .count(),
        50
    );
    assert!(output.contains("results truncated: limit 50 matches"));
}

#[tokio::test]
async fn user_limits_search_results() {
    let path = prepare_scenario("search-scenarios", "user_limits_search_results");
    fs::write(
        path.join("notes.txt"),
        "match one\nmatch two\nmatch three\nmatch four\n",
    )
    .expect("file can be written");
    let (address, mut requests) = RecordedProvider::build_openai()
        .with_response(include_str!(
            "../fixtures/limit_search_results/openai/v1-responses/0001.response.txt"
        ))
        .with_response(include_str!(
            "../fixtures/limit_search_results/openai/v1-responses/0002.response.txt"
        ))
        .start_paused()
        .await;
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_openai(&address)
        .write()
        .expect("the application snapshot can be written");
    let mut application = build_test_app(home.path())
        .with_arguments(&["--tools", "grep"])
        .run();
    application.send_message("Use grep exactly once to search target/search-scenarios/user_limits_search_results/notes.txt for match with limit 2. Report the result.");
    let mut request = receive_request(&mut requests).await;
    send_response(&mut request).await;
    let mut request = receive_request(&mut requests).await;
    let output = super::super::support::get_tool_output(&request, "grep")
        .as_str()
        .expect("the result is text")
        .to_owned();
    assert_eq!(
        output,
        "notes.txt:1:match one\nnotes.txt:2:match two\n[results truncated: limit 2 matches]"
    );
    application
        .wait_for_screen(|screen| read_history(screen).contains("read doc/contributing.md"))
        .await;
    application.press_key(KeyCode::PageUp);
    application
        .wait_for_screen(|screen| read_history(screen).contains("limit 2 matches"))
        .await;
    application.press_control_end();
    send_response(&mut request).await;
    application
        .wait_for_screen(|screen| {
            read_history(screen).contains("The search returned")
                && read_bottom_line(screen).contains('⌛')
        })
        .await;
}

#[tokio::test]
async fn user_requests_more_than_default_search_results() {
    let path = std::path::Path::new("/tmp/shodan-feature-tests/grep-more.txt");
    fs::create_dir_all(path.parent().expect("the file has a parent"))
        .expect("the directory can be created");
    fs::write(path, "match\n".repeat(76)).expect("the file can be written");
    let (address, mut requests) = super::super::support::RecordedProvider::build_openai()
        .with_response(include_str!("../fixtures/request_more_than_default_search_results/openai/v1-responses/0001.response.txt"))
        .with_response(include_str!("../fixtures/request_more_than_default_search_results/openai/v1-responses/0002.response.txt"))
        .start()
        .await;
    let application_home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(application_home.path())
        .build_openai(&address)
        .write()
        .expect("the application snapshot can be written");
    let mut application = build_test_app(application_home.path())
        .with_arguments(&["--tools", "grep"])
        .run();
    application.send_message("Search /tmp/shodan-feature-tests/grep-more.txt for the pattern `match` with a limit of 75.");
    super::super::support::receive_request(&mut requests).await;
    let request = super::super::support::receive_request(&mut requests).await;
    let output = super::super::support::get_tool_output(&request, "grep")
        .as_str()
        .expect("the result is text");
    assert_eq!(
        output
            .lines()
            .filter(|line| line.ends_with(":match"))
            .count(),
        75
    );
    assert!(output.contains("results truncated: limit 75 matches"));
    application
        .wait_for_screen(|screen| {
            let history = read_history(screen);
            history.contains("grep-more.txt") && history.contains("limit 75 matches")
        })
        .await;
    application.stop().await;
    fs::remove_file(path).expect("the file can be removed");
}

#[tokio::test]
async fn user_sees_search_results_truncated_by_size() {
    let path = std::path::Path::new("/tmp/shodan-feature-tests/grep-size.txt");
    fs::create_dir_all(path.parent().expect("the file has a parent"))
        .expect("the directory can be created");
    let line = format!("match {}\n", "a".repeat(490));
    fs::write(path, line.repeat(50)).expect("the file can be written");
    let (address, mut requests) = super::super::support::RecordedProvider::build_openai()
        .with_response(include_str!(
            "../fixtures/see_search_results_truncated_by_size/openai/v1-responses/0001.response.txt"
        ))
        .with_response(include_str!(
            "../fixtures/see_search_results_truncated_by_size/openai/v1-responses/0002.response.txt"
        ))
        .start()
        .await;
    let application_home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(application_home.path())
        .build_openai(&address)
        .write()
        .expect("the application snapshot can be written");
    let mut application = build_test_app(application_home.path())
        .with_arguments(&["--tools", "grep"])
        .run();
    application
        .send_message("Search /tmp/shodan-feature-tests/grep-size.txt for the pattern `match`.");
    super::super::support::receive_request(&mut requests).await;
    let request = super::super::support::receive_request(&mut requests).await;
    let output = super::super::support::get_tool_output(&request, "grep")
        .as_str()
        .expect("the result is text");
    let (results, _) = output
        .split_once("[results truncated: output limit 20 KiB]")
        .expect("results are truncated");
    assert!(results.len() <= 20 * 1024);
    application
        .wait_for_screen(|screen| {
            let history = read_history(screen);
            history.contains("grep-size.txt") && history.contains("output limit 20 KiB")
        })
        .await;
    application.stop().await;
    fs::remove_file(path).expect("the file can be removed");
}

#[tokio::test]
async fn user_searches_with_no_matches() {
    let path = prepare_scenario("search-scenarios", "user_searches_with_no_matches");
    fs::write(path.join("notes.txt"), "hello\n").expect("file can be written");
    let (address, mut requests) = super::super::support::RecordedProvider::build_openai()
        .with_response(include_str!(
            "../fixtures/search_with_no_matches/openai/v1-responses/0001.response.txt"
        ))
        .with_response(include_str!(
            "../fixtures/search_with_no_matches/openai/v1-responses/0002.response.txt"
        ))
        .start_paused()
        .await;
    let application_home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(application_home.path())
        .build_openai(&address)
        .write()
        .expect("the application snapshot can be written");
    let mut application = build_test_app(application_home.path())
        .with_arguments(&["--tools", "grep"])
        .run();
    application.send_message("Use grep once to search target/search-scenarios/user_searches_with_no_matches/notes.txt for missing. Report the result.");
    let mut request = super::super::support::receive_request(&mut requests).await;
    super::super::support::send_response(&mut request).await;
    let mut request = super::super::support::receive_request(&mut requests).await;
    let output = super::super::support::get_tool_output(&request, "grep")
        .as_str()
        .expect("the result is text")
        .to_owned();
    let _screen = application
        .wait_for_screen(|screen| {
            super::super::support::read_history(screen).contains("No matches found")
        })
        .await;
    super::super::support::send_response(&mut request).await;
    application
        .wait_for_screen(|screen| {
            super::super::support::read_history(screen).contains("No matches")
                && super::super::support::read_bottom_line(screen).contains('⌛')
        })
        .await;
    assert_eq!(output, "No matches found");
}

#[tokio::test]
async fn user_searches_invalid_path() {
    prepare_scenario("search-scenarios", "user_searches_invalid_path");
    let (address, mut requests) = super::super::support::RecordedProvider::build_openai()
        .with_response(include_str!(
            "../fixtures/search_invalid_path/openai/v1-responses/0001.response.txt"
        ))
        .with_response(include_str!(
            "../fixtures/search_invalid_path/openai/v1-responses/0002.response.txt"
        ))
        .start_paused()
        .await;
    let application_home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(application_home.path())
        .build_openai(&address)
        .write()
        .expect("the application snapshot can be written");
    let mut application = build_test_app(application_home.path())
        .with_arguments(&["--tools", "grep"])
        .run();
    application.send_message("Use grep once to search target/search-scenarios/user_searches_invalid_path/missing for hello. Do not retry if it fails. Report the result.");
    let mut request = super::super::support::receive_request(&mut requests).await;
    super::super::support::send_response(&mut request).await;
    let mut request = super::super::support::receive_request(&mut requests).await;
    let output = super::super::support::get_tool_output(&request, "grep")
        .as_str()
        .expect("the result is text")
        .to_owned();
    let _screen = application
        .wait_for_screen(|screen| {
            super::super::support::read_history(screen).contains("No such file")
        })
        .await;
    super::super::support::send_response(&mut request).await;
    application
        .wait_for_screen(|screen| {
            super::super::support::read_history(screen).contains("The grep")
                && super::super::support::read_bottom_line(screen).contains('⌛')
        })
        .await;
    assert!(output.contains("No such file"));
}
