use crate::features::support::{build_app_snapshot, build_test_app};
use std::fs;

#[tokio::test]
async fn user_finds_many_paths() {
    let path = std::path::Path::new("/tmp/shodan-feature-tests/find-many");
    fs::create_dir_all(path).expect("the directory can be created");
    for number in 0..101 {
        fs::write(path.join(format!("file-{number:03}.txt")), "").expect("file can be written");
    }
    let (address, mut requests) = super::super::support::RecordedProvider::build_openai()
        .with_response(include_str!(
            "../fixtures/find_many_paths/openai/v1-responses/0001.response.txt"
        ))
        .with_response(include_str!(
            "../fixtures/find_many_paths/openai/v1-responses/0002.response.txt"
        ))
        .start()
        .await;
    let application_home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(application_home.path())
        .build_openai(&address)
        .write()
        .expect("the application snapshot can be written");
    let mut application = build_test_app(application_home.path())
        .with_arguments(&["--tools", "find"])
        .run();
    application.send_message("Find *.txt in /tmp/shodan-feature-tests/find-many.");
    super::super::support::receive_request(&mut requests).await;
    let request = super::super::support::receive_request(&mut requests).await;
    let output = super::super::support::get_tool_output(&request, "find")
        .as_str()
        .expect("the result is text")
        .to_owned();
    assert_eq!(
        output
            .lines()
            .filter(|line| line.starts_with("file-"))
            .count(),
        100
    );
    assert!(output.contains("[results truncated]"));
    application
        .wait_for_screen(|screen| {
            let history = super::super::support::read_history(screen);
            history.contains("file-") && history.contains("results truncated")
        })
        .await;
    application.stop().await;
    fs::remove_dir_all(path).expect("the scenario directory can be removed");
}

#[tokio::test]
async fn user_finds_files() {
    let path = std::path::Path::new("/tmp/shodan-feature-tests/find-files");
    fs::create_dir_all(path.join("src/nested")).expect("the directory can be created");
    fs::write(path.join("src/main.rs"), "").expect("the file can be written");
    fs::write(path.join("src/nested/lib.rs"), "").expect("the file can be written");
    let (address, mut provider) = super::super::support::RecordedProvider::build_openai()
        .with_response(include_str!(
            "../fixtures/find_files/openai/v1-responses/0001.response.txt"
        ))
        .with_response(include_str!(
            "../fixtures/find_files/openai/v1-responses/0002.response.txt"
        ))
        .start()
        .await;
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_openai(&address)
        .write()
        .expect("the application snapshot can be written");
    let mut application = build_test_app(home.path())
        .with_arguments(&["--tools", "find"])
        .run();
    application.send_message("Find *.rs in /tmp/shodan-feature-tests/find-files/src.");
    super::super::support::receive_request(&mut provider).await;
    super::super::support::receive_request(&mut provider).await;
    application
        .wait_for_screen(|screen| {
            let history = super::super::support::read_history(screen);
            history.contains("find pattern=")
                && history.contains("main.rs")
                && history.contains("nested/lib.rs")
                && history.contains("Found:")
        })
        .await;
    application.stop().await;
    fs::remove_dir_all(path).expect("the scenario directory can be removed");
}

#[tokio::test]
async fn user_finds_hidden_entries() {
    let path = std::path::Path::new("/tmp/shodan-feature-tests/find-hidden");
    fs::create_dir_all(path).expect("the directory can be created");
    fs::write(path.join(".gitignore"), ".ignored\n").expect("the file can be written");
    fs::write(path.join(".settings"), "").expect("the file can be written");
    fs::write(path.join(".ignored"), "").expect("the file can be written");
    let (address, mut provider) = super::super::support::RecordedProvider::build_openai()
        .with_response(include_str!(
            "../fixtures/find_hidden_entries/openai/v1-responses/0001.response.txt"
        ))
        .with_response(include_str!(
            "../fixtures/find_hidden_entries/openai/v1-responses/0002.response.txt"
        ))
        .start()
        .await;
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_openai(&address)
        .write()
        .expect("the application snapshot can be written");
    let mut application = build_test_app(home.path())
        .with_arguments(&["--tools", "find"])
        .run();
    application
        .send_message("Use find with pattern `.*` in /tmp/shodan-feature-tests/find-hidden.");
    super::super::support::receive_request(&mut provider).await;
    super::super::support::receive_request(&mut provider).await;
    application
        .wait_for_screen(|screen| {
            let history = super::super::support::read_history(screen);
            history.contains(".settings") && !history.contains(".ignored")
        })
        .await;
    application.stop().await;
    fs::remove_dir_all(path).expect("the scenario directory can be removed");
}

#[tokio::test]
async fn user_finds_directory() {
    let path = std::path::Path::new("/tmp/shodan-feature-tests/find-directory");
    fs::create_dir_all(path.join("assets")).expect("the directory can be created");
    let (address, mut provider) = super::super::support::RecordedProvider::build_openai()
        .with_response(include_str!(
            "../fixtures/find_directory/openai/v1-responses/0001.response.txt"
        ))
        .with_response(include_str!(
            "../fixtures/find_directory/openai/v1-responses/0002.response.txt"
        ))
        .start()
        .await;
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_openai(&address)
        .write()
        .expect("the application snapshot can be written");
    let mut application = build_test_app(home.path())
        .with_arguments(&["--tools", "find"])
        .run();
    application.send_message(
        "Find `assets` in /tmp/shodan-feature-tests/find-directory using pattern `assets`.",
    );
    super::super::support::receive_request(&mut provider).await;
    super::super::support::receive_request(&mut provider).await;
    application
        .wait_for_screen(|screen| {
            let history = super::super::support::read_history(screen);
            history.contains("assets/")
        })
        .await;
    application.stop().await;
    fs::remove_dir_all(path).expect("the scenario directory can be removed");
}

#[tokio::test]
async fn user_limits_results() {
    let path = std::path::Path::new("/tmp/shodan-feature-tests/find-limit");
    fs::create_dir_all(path).expect("the directory can be created");
    for file in ["a.txt", "b.txt", "c.txt"] {
        fs::write(path.join(file), "").expect("the file can be written");
    }
    let (address, mut provider) = super::super::support::RecordedProvider::build_openai()
        .with_response(include_str!(
            "../fixtures/limit_results/openai/v1-responses/0001.response.txt"
        ))
        .with_response(include_str!(
            "../fixtures/limit_results/openai/v1-responses/0002.response.txt"
        ))
        .start()
        .await;
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_openai(&address)
        .write()
        .expect("the application snapshot can be written");
    let mut application = build_test_app(home.path())
        .with_arguments(&["--tools", "find"])
        .run();
    application
        .send_message("Find *.txt in /tmp/shodan-feature-tests/find-limit with a limit of 2.");
    super::super::support::receive_request(&mut provider).await;
    super::super::support::receive_request(&mut provider).await;
    application
        .wait_for_screen(|screen| {
            let history = super::super::support::read_history(screen);
            history.contains("a.txt")
                && history.contains("b.txt")
                && !history.contains("c.txt")
                && history.contains("results truncated")
        })
        .await;
    application.stop().await;
    fs::remove_dir_all(path).expect("the scenario directory can be removed");
}

#[tokio::test]
async fn user_finds_no_matching_paths() {
    let path = std::path::Path::new("/tmp/shodan-feature-tests/find-empty");
    fs::create_dir_all(path).expect("the directory can be created");
    let (address, mut provider) = super::super::support::RecordedProvider::build_openai()
        .with_response(include_str!(
            "../fixtures/find_no_matching_paths/openai/v1-responses/0001.response.txt"
        ))
        .with_response(include_str!(
            "../fixtures/find_no_matching_paths/openai/v1-responses/0002.response.txt"
        ))
        .start()
        .await;
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_openai(&address)
        .write()
        .expect("the application snapshot can be written");
    let mut application = build_test_app(home.path())
        .with_arguments(&["--tools", "find"])
        .run();
    application.send_message("Find *.missing in /tmp/shodan-feature-tests/find-empty.");
    super::super::support::receive_request(&mut provider).await;
    super::super::support::receive_request(&mut provider).await;
    application
        .wait_for_screen(|screen| {
            let history = super::super::support::read_history(screen);
            history.contains("No paths found")
        })
        .await;
    application.stop().await;
    fs::remove_dir_all(path).expect("the scenario directory can be removed");
}

#[tokio::test]
async fn user_searches_invalid_directory() {
    let path = std::path::Path::new("/tmp/shodan-feature-tests/find-invalid");
    fs::create_dir_all(path).expect("the directory can be created");
    let (address, mut provider) = super::super::support::RecordedProvider::build_openai()
        .with_response(include_str!(
            "../fixtures/search_invalid_directory/openai/v1-responses/0001.response.txt"
        ))
        .with_response(include_str!(
            "../fixtures/search_invalid_directory/openai/v1-responses/0002.response.txt"
        ))
        .start()
        .await;
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_openai(&address)
        .write()
        .expect("the application snapshot can be written");
    let mut application = build_test_app(home.path())
        .with_arguments(&["--tools", "find"])
        .run();
    application.send_message("Find *.rs in /tmp/shodan-feature-tests/find-invalid/missing.");
    super::super::support::receive_request(&mut provider).await;
    super::super::support::receive_request(&mut provider).await;
    application
        .wait_for_screen(|screen| {
            let history = super::super::support::read_history(screen);
            history.contains("find pattern=") && history.contains("No such file")
        })
        .await;
    application.stop().await;
    fs::remove_dir_all(path).expect("the scenario directory can be removed");
}
