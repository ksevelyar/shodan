use std::fs;

use super::super::support::{
    RecordedProvider, create_openai_home, prepare_scenario, read_bottom_line, read_history,
    receive_request, run_test_application, run_tool_scenario, send_response_bytes,
};
use crossterm::event::KeyCode;
use shodan::settings::build_settings;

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
    let (output, _) =
        run_tool_scenario("user_searches_file_contents", "grep", "Use grep once to search target/search-scenarios/user_searches_file_contents/src for fn main. Report the result.", "main.rs:1:fn main()").await;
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
    let (output, _) =
        run_tool_scenario("user_searches_with_file_filter", "grep", "Use grep once to search target/search-scenarios/user_searches_with_file_filter/src for hello with glob *.rs. Report the result.", "main.rs:1:hello").await;
    assert_eq!(output, "main.rs:1:hello");
}

#[tokio::test]
async fn user_searches_for_literal_text_without_regard_to_case() {
    let path = prepare_scenario(
        "search-scenarios",
        "user_searches_for_literal_text_without_regard_to_case",
    );
    fs::write(path.join("notes.txt"), "Version 1.0\n").expect("file can be written");
    let (output, screen) = run_tool_scenario(
        "user_searches_for_literal_text_without_regard_to_case",
        "grep",
        "Use grep once to search target/search-scenarios/user_searches_for_literal_text_without_regard_to_case/notes.txt for literal text version 1.0 ignoring case. Report the result.",
        "notes.txt:1:Version 1.0",
    )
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
    let (output, _) = run_tool_scenario(
        "user_searches_directory_with_ignored_files",
        "grep",
        "Use grep once to search target/search-scenarios/user_searches_directory_with_ignored_files for hello. Report the result.",
        ".notes:1:hello",
    )
    .await;
    assert_eq!(output, ".notes:1:hello");
}

#[tokio::test]
async fn user_sees_truncated_search_results() {
    let path = prepare_scenario("search-scenarios", "user_sees_truncated_search_results");
    fs::write(path.join("notes.txt"), "match\n".repeat(101)).expect("file can be written");
    let (output, _) = run_tool_scenario(
        "user_sees_truncated_search_results",
        "grep",
        "Use grep once to search target/search-scenarios/user_sees_truncated_search_results for match. Report the result.",
        "results truncated",
    )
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
    let (address, mut requests) = RecordedProvider::new().start_openai().await;
    let home = create_openai_home(&address);
    let settings = build_settings(home.path().to_owned(), Vec::new()).expect("settings are valid");
    let mut application = run_test_application(settings);
    application.send_message("Use grep exactly once to search target/search-scenarios/user_limits_search_results/notes.txt for match with limit 2. Report the result.");
    let request = receive_request(&mut requests).await;
    send_response_bytes(
        &request,
        include_str!("../fixtures/openai/tools/user_limits_search_results/response-1.txt"),
    )
    .await;
    let request = receive_request(&mut requests).await;
    let input = request.body["input"].as_array().expect("input is an array");
    let call = input
        .iter()
        .find(|item| item["type"] == "function_call" && item["name"] == "grep")
        .expect("the model called grep");
    let output = input
        .iter()
        .find(|item| item["type"] == "function_call_output" && item["call_id"] == call["call_id"])
        .expect("the model receives the result")["output"]
        .as_str()
        .expect("the result is text");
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
    send_response_bytes(
        &request,
        include_str!("../fixtures/openai/tools/user_limits_search_results/response-2.txt"),
    )
    .await;
    application
        .wait_for_screen(|screen| {
            read_history(screen).contains("The search returned")
                && read_bottom_line(screen).contains('⏱')
        })
        .await;
}

#[tokio::test]
async fn user_requests_more_than_default_search_results() {
    let path = prepare_scenario(
        "search-scenarios",
        "user_requests_more_than_default_search_results",
    );
    fs::write(path.join("notes.txt"), "match\n".repeat(80)).expect("file can be written");
    let output = super::super::support::run_recorded_tool_call(
        "grep",
        include_str!(
            "../fixtures/openai/tools/user_requests_more_than_default_search_results/response-1.txt"
        ),
    )
    .await;
    assert_eq!(
        output
            .lines()
            .filter(|line| line.ends_with(":match"))
            .count(),
        75
    );
    assert!(output.contains("results truncated: limit 75 matches"));
}

#[tokio::test]
async fn user_sees_search_results_truncated_by_size() {
    let path = prepare_scenario(
        "search-scenarios",
        "user_sees_search_results_truncated_by_size",
    );
    let line = format!("match {}\n", "a".repeat(490));
    fs::write(path.join("notes.txt"), line.repeat(80)).expect("file can be written");
    let output = super::super::support::run_recorded_tool_call(
        "grep",
        include_str!(
            "../fixtures/openai/tools/user_sees_search_results_truncated_by_size/response-1.txt"
        ),
    )
    .await;
    let (results, _) = output
        .split_once("[results truncated: output limit 20 KiB]")
        .expect("results are truncated");
    assert!(results.len() <= 20 * 1024);
    assert!(results.lines().count() < 80);
}

#[tokio::test]
async fn user_searches_with_no_matches() {
    let path = prepare_scenario("search-scenarios", "user_searches_with_no_matches");
    fs::write(path.join("notes.txt"), "hello\n").expect("file can be written");
    let (output, _) =
        run_tool_scenario("user_searches_with_no_matches", "grep", "Use grep once to search target/search-scenarios/user_searches_with_no_matches/notes.txt for missing. Report the result.", "No matches found").await;
    assert_eq!(output, "No matches found");
}

#[tokio::test]
async fn user_searches_invalid_path() {
    prepare_scenario("search-scenarios", "user_searches_invalid_path");
    let (output, _) = run_tool_scenario("user_searches_invalid_path", "grep", "Use grep once to search target/search-scenarios/user_searches_invalid_path/missing for hello. Do not retry if it fails. Report the result.", "No such file").await;
    assert!(output.contains("No such file"));
}
