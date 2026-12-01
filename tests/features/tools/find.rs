use std::fs;

use super::super::support::{prepare_scenario, run_tool_scenario};

#[tokio::test]
async fn user_finds_many_paths() {
    let path = prepare_scenario("find-scenarios", "user_finds_many_paths");
    for number in 0..201 {
        fs::write(path.join(format!("file-{number:03}.txt")), "").expect("file can be written");
    }
    let output = super::super::support::run_recorded_tool_call(
        "find",
        include_str!("../fixtures/openai/tools/user_finds_many_paths/response-1.txt"),
    )
    .await;
    assert_eq!(
        output
            .lines()
            .filter(|line| line.starts_with("file-"))
            .count(),
        100
    );
    assert!(output.contains("[results truncated]"));
}

#[tokio::test]
async fn user_finds_files() {
    let path = prepare_scenario("find-scenarios", "user_finds_files");
    fs::create_dir_all(path.join("src/nested")).expect("directory can be created");
    fs::write(path.join("src/main.rs"), "").expect("file can be written");
    fs::write(path.join("src/nested/lib.rs"), "").expect("file can be written");
    let (output, _) = run_tool_scenario("user_finds_files", "find", "Use find once to find *.rs within target/find-scenarios/user_finds_files/src. Report the result.", "nested/lib.rs").await;
    assert!(output.contains("main.rs"));
    assert!(output.contains("nested/lib.rs"));
}

#[tokio::test]
async fn user_finds_hidden_entries() {
    let path = prepare_scenario("find-scenarios", "user_finds_hidden_entries");
    fs::write(path.join(".gitignore"), ".ignored\n").expect("file can be written");
    fs::write(path.join(".settings"), "").expect("file can be written");
    fs::write(path.join(".ignored"), "").expect("file can be written");
    let (output, _) = run_tool_scenario("user_finds_hidden_entries", "find", "Call the find tool named find exactly once with pattern .* and path target/find-scenarios/user_finds_hidden_entries. Do not use bash. Report the result.", ".settings").await;
    assert_eq!(output, ".gitignore\n.settings");
}

#[tokio::test]
async fn user_finds_directory() {
    let path = prepare_scenario("find-scenarios", "user_finds_directory");
    fs::create_dir_all(path.join("assets")).expect("directory can be created");
    let (output, _) = run_tool_scenario("user_finds_directory", "find", "Use find once to find assets within target/find-scenarios/user_finds_directory. Report the result.", "assets/").await;
    assert_eq!(output, "assets/");
}

#[tokio::test]
async fn user_limits_results() {
    let path = prepare_scenario("find-scenarios", "user_limits_results");
    for file in ["a.txt", "b.txt", "c.txt"] {
        fs::write(path.join(file), "").expect("file can be written");
    }
    let (output, screen) = run_tool_scenario("user_limits_results", "find", "Use find once to find *.txt within target/find-scenarios/user_limits_results with a limit of 2. Report the result.", "results truncated").await;
    assert_eq!(output, "a.txt\nb.txt\n[results truncated]");
    let history = super::super::support::read_history(&screen);
    assert!(history.contains(
        "find pattern=\"*.txt\" path=\"target/find-scenarios/user_limits_results\" limit=2"
    ));
}

#[tokio::test]
async fn user_finds_no_matching_paths() {
    prepare_scenario("find-scenarios", "user_finds_no_matching_paths");
    let (output, _) =
        run_tool_scenario("user_finds_no_matching_paths", "find", "Use find once to find *.missing within target/find-scenarios/user_finds_no_matching_paths. Report the result.", "No paths found").await;
    assert_eq!(output, "No paths found");
}

#[tokio::test]
async fn user_searches_invalid_directory() {
    prepare_scenario("find-scenarios", "user_searches_invalid_directory");
    let (output, _) =
        run_tool_scenario("user_searches_invalid_directory", "find", "Use find once to find *.rs within target/find-scenarios/user_searches_invalid_directory/missing. Do not retry if it fails. Report the result.", "No such file").await;
    assert!(output.contains("No such file"));
}
