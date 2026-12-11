use crate::features::support::{build_app_snapshot, build_test_app};
use std::fs;

use super::super::support::prepare_scenario;

#[tokio::test]
async fn user_finds_many_paths() {
    let path = prepare_scenario("find-scenarios", "user_finds_many_paths");
    for number in 0..201 {
        fs::write(path.join(format!("file-{number:03}.txt")), "").expect("file can be written");
    }
    let (address, mut requests) = super::super::support::RecordedProvider::new()
        .start_openai()
        .await;
    let application_home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(application_home.path())
        .build_openai(&address)
        .write()
        .expect("the application snapshot can be written");
    let application = build_test_app(application_home.path())
        .with_arguments(&["--tools", "find"])
        .run();
    application.send_message("Run the requested tool.");
    let request = super::super::support::receive_request(&mut requests).await;
    super::super::support::send_response_bytes(
        &request,
        include_str!("../fixtures/find_many_paths/openai/v1-responses/0001.response.txt"),
    )
    .await;
    let request = super::super::support::receive_request(&mut requests).await;
    let output = super::super::support::get_tool_output(&request, "find")
        .as_str()
        .expect("the result is text");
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
    let (address, mut requests) = super::super::support::RecordedProvider::new()
        .start_openai()
        .await;
    let application_home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(application_home.path())
        .build_openai(&address)
        .write()
        .expect("the application snapshot can be written");
    let mut application = build_test_app(application_home.path())
        .with_arguments(&["--tools", "find"])
        .run();
    application.send_message("Use find once to find *.rs within target/find-scenarios/user_finds_files/src. Report the result.");
    let request = super::super::support::receive_request(&mut requests).await;
    super::super::support::send_response_bytes(
        &request,
        include_str!("../fixtures/find_files/openai/v1-responses/0001.response.txt"),
    )
    .await;
    let request = super::super::support::receive_request(&mut requests).await;
    let output = super::super::support::get_tool_output(&request, "find")
        .as_str()
        .expect("the result is text");
    let _screen = application
        .wait_for_screen(|screen| {
            super::super::support::read_history(screen).contains("nested/lib.rs")
        })
        .await;
    super::super::support::send_response_bytes(
        &request,
        include_str!("../fixtures/find_files/openai/v1-responses/0002.response.txt"),
    )
    .await;
    application
        .wait_for_screen(|screen| {
            super::super::support::read_history(screen).contains("Found two")
                && super::super::support::read_bottom_line(screen).contains('⌛')
        })
        .await;
    assert!(output.contains("main.rs"));
    assert!(output.contains("nested/lib.rs"));
}

#[tokio::test]
async fn user_finds_hidden_entries() {
    let path = prepare_scenario("find-scenarios", "user_finds_hidden_entries");
    fs::write(path.join(".gitignore"), ".ignored\n").expect("file can be written");
    fs::write(path.join(".settings"), "").expect("file can be written");
    fs::write(path.join(".ignored"), "").expect("file can be written");
    let (address, mut requests) = super::super::support::RecordedProvider::new()
        .start_openai()
        .await;
    let application_home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(application_home.path())
        .build_openai(&address)
        .write()
        .expect("the application snapshot can be written");
    let mut application = build_test_app(application_home.path())
        .with_arguments(&["--tools", "find"])
        .run();
    application.send_message("Call the find tool named find exactly once with pattern .* and path target/find-scenarios/user_finds_hidden_entries. Do not use bash. Report the result.");
    let request = super::super::support::receive_request(&mut requests).await;
    super::super::support::send_response_bytes(
        &request,
        include_str!("../fixtures/find_hidden_entries/openai/v1-responses/0001.response.txt"),
    )
    .await;
    let request = super::super::support::receive_request(&mut requests).await;
    let output = super::super::support::get_tool_output(&request, "find")
        .as_str()
        .expect("the result is text");
    let _screen = application
        .wait_for_screen(|screen| super::super::support::read_history(screen).contains(".settings"))
        .await;
    super::super::support::send_response_bytes(
        &request,
        include_str!("../fixtures/find_hidden_entries/openai/v1-responses/0002.response.txt"),
    )
    .await;
    application
        .wait_for_screen(|screen| {
            super::super::support::read_history(screen).contains("The find")
                && super::super::support::read_bottom_line(screen).contains('⌛')
        })
        .await;
    assert_eq!(output, ".gitignore\n.settings");
}

#[tokio::test]
async fn user_finds_directory() {
    let path = prepare_scenario("find-scenarios", "user_finds_directory");
    fs::create_dir_all(path.join("assets")).expect("directory can be created");
    let (address, mut requests) = super::super::support::RecordedProvider::new()
        .start_openai()
        .await;
    let application_home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(application_home.path())
        .build_openai(&address)
        .write()
        .expect("the application snapshot can be written");
    let mut application = build_test_app(application_home.path())
        .with_arguments(&["--tools", "find"])
        .run();
    application.send_message("Use find once to find assets within target/find-scenarios/user_finds_directory. Report the result.");
    let request = super::super::support::receive_request(&mut requests).await;
    super::super::support::send_response_bytes(
        &request,
        include_str!("../fixtures/find_directory/openai/v1-responses/0001.response.txt"),
    )
    .await;
    let request = super::super::support::receive_request(&mut requests).await;
    let output = super::super::support::get_tool_output(&request, "find")
        .as_str()
        .expect("the result is text");
    let _screen = application
        .wait_for_screen(|screen| super::super::support::read_history(screen).contains("assets/"))
        .await;
    super::super::support::send_response_bytes(
        &request,
        include_str!("../fixtures/find_directory/openai/v1-responses/0002.response.txt"),
    )
    .await;
    application
        .wait_for_screen(|screen| {
            super::super::support::read_history(screen)
                .contains("Found: target/find-scenarios/user_finds_directory/assets/")
                && super::super::support::read_bottom_line(screen).contains('⌛')
        })
        .await;
    assert_eq!(output, "assets/");
}

#[tokio::test]
async fn user_limits_results() {
    let path = prepare_scenario("find-scenarios", "user_limits_results");
    for file in ["a.txt", "b.txt", "c.txt"] {
        fs::write(path.join(file), "").expect("file can be written");
    }
    let (address, mut requests) = super::super::support::RecordedProvider::new()
        .start_openai()
        .await;
    let application_home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(application_home.path())
        .build_openai(&address)
        .write()
        .expect("the application snapshot can be written");
    let mut application = build_test_app(application_home.path())
        .with_arguments(&["--tools", "find"])
        .run();
    application.send_message("Use find once to find *.txt within target/find-scenarios/user_limits_results with a limit of 2. Report the result.");
    let request = super::super::support::receive_request(&mut requests).await;
    super::super::support::send_response_bytes(
        &request,
        include_str!("../fixtures/limit_results/openai/v1-responses/0001.response.txt"),
    )
    .await;
    let request = super::super::support::receive_request(&mut requests).await;
    let output = super::super::support::get_tool_output(&request, "find")
        .as_str()
        .expect("the result is text");
    let screen = application
        .wait_for_screen(|screen| {
            super::super::support::read_history(screen).contains("results truncated")
        })
        .await;
    super::super::support::send_response_bytes(
        &request,
        include_str!("../fixtures/limit_results/openai/v1-responses/0002.response.txt"),
    )
    .await;
    application
        .wait_for_screen(|screen| {
            super::super::support::read_history(screen).contains("The search")
                && super::super::support::read_bottom_line(screen).contains('⌛')
        })
        .await;
    assert_eq!(output, "a.txt\nb.txt\n[results truncated]");
    let history = super::super::support::read_history(&screen);
    assert!(history.contains(
        "find pattern=\"*.txt\" path=\"target/find-scenarios/user_limits_results\" limit=2"
    ));
}

#[tokio::test]
async fn user_finds_no_matching_paths() {
    prepare_scenario("find-scenarios", "user_finds_no_matching_paths");
    let (address, mut requests) = super::super::support::RecordedProvider::new()
        .start_openai()
        .await;
    let application_home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(application_home.path())
        .build_openai(&address)
        .write()
        .expect("the application snapshot can be written");
    let mut application = build_test_app(application_home.path())
        .with_arguments(&["--tools", "find"])
        .run();
    application.send_message("Use find once to find *.missing within target/find-scenarios/user_finds_no_matching_paths. Report the result.");
    let request = super::super::support::receive_request(&mut requests).await;
    super::super::support::send_response_bytes(
        &request,
        include_str!("../fixtures/find_no_matching_paths/openai/v1-responses/0001.response.txt"),
    )
    .await;
    let request = super::super::support::receive_request(&mut requests).await;
    let output = super::super::support::get_tool_output(&request, "find")
        .as_str()
        .expect("the result is text");
    let _screen = application
        .wait_for_screen(|screen| {
            super::super::support::read_history(screen).contains("No paths found")
        })
        .await;
    super::super::support::send_response_bytes(
        &request,
        include_str!("../fixtures/find_no_matching_paths/openai/v1-responses/0002.response.txt"),
    )
    .await;
    application
        .wait_for_screen(|screen| {
            super::super::support::read_history(screen).contains("No paths")
                && super::super::support::read_bottom_line(screen).contains('⌛')
        })
        .await;
    assert_eq!(output, "No paths found");
}

#[tokio::test]
async fn user_searches_invalid_directory() {
    prepare_scenario("find-scenarios", "user_searches_invalid_directory");
    let (address, mut requests) = super::super::support::RecordedProvider::new()
        .start_openai()
        .await;
    let application_home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(application_home.path())
        .build_openai(&address)
        .write()
        .expect("the application snapshot can be written");
    let mut application = build_test_app(application_home.path())
        .with_arguments(&["--tools", "find"])
        .run();
    application.send_message("Use find once to find *.rs within target/find-scenarios/user_searches_invalid_directory/missing. Do not retry if it fails. Report the result.");
    let request = super::super::support::receive_request(&mut requests).await;
    super::super::support::send_response_bytes(
        &request,
        include_str!("../fixtures/search_invalid_directory/openai/v1-responses/0001.response.txt"),
    )
    .await;
    let request = super::super::support::receive_request(&mut requests).await;
    let output = super::super::support::get_tool_output(&request, "find")
        .as_str()
        .expect("the result is text");
    let _screen = application
        .wait_for_screen(|screen| {
            super::super::support::read_history(screen).contains("No such file")
        })
        .await;
    super::super::support::send_response_bytes(
        &request,
        include_str!("../fixtures/search_invalid_directory/openai/v1-responses/0002.response.txt"),
    )
    .await;
    application
        .wait_for_screen(|screen| {
            super::super::support::read_history(screen).contains("The search")
                && super::super::support::read_bottom_line(screen).contains('⌛')
        })
        .await;
    assert!(output.contains("No such file"));
}
