use crate::features::support::{
    BLENDER_TOOLS_TRANSCRIPT, MockedMcp, RecordedProvider, build_app_snapshot, build_test_app,
    configure_blender_server, get_project_session_path, read_screen, receive_request,
    wait_for_session_unlock,
};

#[tokio::test]
async fn user_views_prompt_and_available_tools() {
    let (address, _requests) = RecordedProvider::build_llama().start().await;
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_llama(&address)
        .build_file(
            ".shodan/system-prompts/blender.md",
            "---\ndefault: true\ntools: [edit, bash, ls, read, grep, find, write, fetch]\nmcp_servers: [blender]\n---\nBlender assistant",
        )
        .write()
        .expect("the application snapshot can be written");
    let blender = MockedMcp::new(std::path::Path::new(BLENDER_TOOLS_TRANSCRIPT));
    configure_blender_server(home.path(), blender.command());
    let mut application = build_test_app(home.path())
        .with_system_prompt("blender")
        .run();
    application
        .wait_for_screen(|screen| read_screen(screen).contains("blender 34"))
        .await;
}

#[tokio::test]
async fn user_views_session_start() {
    let (address, mut requests) = RecordedProvider::build_llama()
        .with_response(include_str!(
            "../fixtures/llama/start_session_and_scroll_through_long_response/0001.response.txt"
        ))
        .start_paused()
        .await;
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_llama(&address)
        .write()
        .expect("the application snapshot can be written");
    let mut application = build_test_app(home.path()).run();
    application
        .wait_for_screen(|screen| read_screen(screen).contains("blank 0"))
        .await;
    application.send_message("Hello");
    let mut request = receive_request(&mut requests).await;
    crate::features::support::send_response(&mut request).await;
    let directory = home.path().join(get_project_session_path(""));
    let session = std::fs::read_dir(directory)
        .expect("session directory exists")
        .map(|entry| entry.expect("session entry exists").path())
        .find(|path| {
            path.extension()
                .is_some_and(|extension| extension == "jsonl")
        })
        .expect("session file exists");
    let contents = std::fs::read_to_string(session).expect("the session can be read");
    let record: serde_json::Value =
        serde_json::from_str(contents.lines().next().expect("the system message exists"))
            .expect("the system message is valid");
    let timestamp = time::OffsetDateTime::parse(
        record["system_message"]["timestamp"]
            .as_str()
            .expect("the timestamp is text"),
        &time::format_description::well_known::Rfc3339,
    )
    .expect("the timestamp is valid");
    let offset = time::UtcOffset::local_offset_at(timestamp).unwrap_or(time::UtcOffset::UTC);
    let format =
        time::macros::format_description!("[year repr:last_two]-[month]-[day] [hour]:[minute]");
    let start = timestamp
        .to_offset(offset)
        .format(format)
        .expect("the start can be formatted");
    let screen = application
        .wait_for_screen(|screen| read_screen(screen).contains(&start))
        .await;
    let heading: String = (0..screen.area.width)
        .map(|column| screen[(column, 0)].symbol())
        .collect();
    assert!(heading.ends_with(&format!("{start} ─╯")));
    drop(application);
    wait_for_session_unlock(home.path()).await;
    let mut resumed = build_test_app(home.path())
        .with_arguments(&["--session", "0"])
        .run();
    resumed
        .wait_for_screen(|screen| read_screen(screen).contains(&start))
        .await;
}
