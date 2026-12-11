use super::support::{
    MockedMcp, RecordedProvider, configure_blender_server, read_history, receive_request,
};
use crate::features::support::{build_app_snapshot, build_test_app};
use std::path::Path;

const PROMPT: &str = "Create a low-poly blockout of the character in `tests/features/fixtures/akira_blockout/akira.png` using three colors.\n\nWhen finished, save the model as a `.blend` file and a preview as a `.png` file in `/tmp/shodan/`. Focus Blender on the character’s silhouette, show me the Blender viewport as a PNG limited to 256 KiB, and report both file paths. Do not apply the size limit to the saved preview file.";
const TRANSCRIPT: &str =
    "tests/features/fixtures/akira_blockout/mcp/blender/character_blockout.jsonl";
const RESPONSES: [&str; 4] = [
    include_str!("fixtures/akira_blockout/openai/v1-responses/0001.response.txt"),
    include_str!("fixtures/akira_blockout/openai/v1-responses/0002.response.txt"),
    include_str!("fixtures/akira_blockout/openai/v1-responses/0003.response.txt"),
    include_str!("fixtures/akira_blockout/openai/v1-responses/0004.response.txt"),
];

fn get_blender_transcript() -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join(TRANSCRIPT)
}

#[tokio::test]
async fn user_creates_character_blockout_from_reference_image() {
    let (address, mut requests) = RecordedProvider::build_openai()
        .with_response(RESPONSES[0])
        .with_response(RESPONSES[1])
        .with_response(RESPONSES[2])
        .with_response(RESPONSES[3])
        .start_paused()
        .await;
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_openai(&address)
        .write()
        .expect("the application snapshot can be written");
    let transcript = get_blender_transcript();
    let blender = MockedMcp::new(&transcript);
    configure_blender_server(home.path(), blender.command());
    let mut application = build_test_app(home.path())
        .with_arguments(&[
            "--system-prompt",
            "blank",
            "--tools",
            "read",
            "--mcp",
            "blender",
        ])
        .with_terminal_size(160, 80)
        .run();
    application.paste_text(PROMPT);
    application.press_key(crossterm::event::KeyCode::Enter);

    let mut request = receive_request(&mut requests).await;
    crate::features::support::send_response(&mut request).await;
    let mut request = receive_request(&mut requests).await;
    assert!(
        request.body["input"]
            .as_array()
            .expect("provider input exists")
            .iter()
            .any(|item| item["type"] == "function_call" && item["name"] == "read")
    );
    application
        .wait_for_screen(|screen| read_history(screen).contains("akira_blockout/akira.png"))
        .await;
    crate::features::support::send_response(&mut request).await;

    let mut request = receive_request(&mut requests).await;
    let input = request.body["input"]
        .as_array()
        .expect("provider input exists");
    assert!(
        input.iter().any(|item| item["type"] == "function_call"
            && item["name"] == "blender_execute_blender_code")
    );
    assert!(input.iter().any(|item| {
        item["type"] == "function_call_output"
            && item["output"].as_str().is_some_and(|output| {
                output.contains("akira_character.blend") && output.contains("akira_preview.png")
            })
    }));
    application
        .wait_for_screen(|screen| read_history(screen).contains("akira_character.blend"))
        .await;
    crate::features::support::send_response(&mut request).await;

    let mut request = receive_request(&mut requests).await;
    let input = request.body["input"]
        .as_array()
        .expect("provider input exists");
    let call = input
        .iter()
        .find(|item| {
            item["type"] == "function_call"
                && item["name"] == "blender_get_screenshot_of_area_as_image"
        })
        .expect("the model requests the viewport");
    let result = input
        .iter()
        .find(|item| item["type"] == "function_call_output" && item["call_id"] == call["call_id"])
        .expect("the provider receives the viewport");
    let image = super::support::recorded_mcp_image(&transcript);
    let content = result["output"]
        .as_array()
        .expect("the viewport contains an image");
    assert_eq!(content.len(), 1);
    assert_eq!(content[0]["type"], "input_image");
    assert!(
        content[0]["image_url"]
            .as_str()
            .is_some_and(|url| url == format!("data:image/png;base64,{image}"))
    );
    crate::features::support::send_response(&mut request).await;
    application
        .wait_for_screen(|screen| {
            let history = read_history(screen);
            history.contains("akira_character.blend") && history.contains("akira_preview.png")
        })
        .await;
}

#[tokio::test]
async fn user_records_mcp_interactions() {
    let (address, mut requests) = RecordedProvider::build_openai()
        .with_response(RESPONSES[0])
        .with_response(RESPONSES[1])
        .with_response(RESPONSES[2])
        .with_response(RESPONSES[3])
        .start()
        .await;
    let home = tempfile::tempdir().expect("the test home can be created");
    build_app_snapshot(home.path())
        .build_openai(&address)
        .build_file(
            "tests/features/fixtures/akira_blockout/akira.png",
            include_bytes!("fixtures/akira_blockout/akira.png"),
        )
        .write()
        .expect("the application snapshot can be written");
    let transcript = get_blender_transcript();
    let blender = MockedMcp::new(&transcript);
    configure_blender_server(home.path(), blender.command());
    let process = tokio::process::Command::new(env!("CARGO_BIN_EXE_shdn"))
        .env("HOME", home.path())
        .current_dir(home.path())
        .args([
            "--record",
            "--system-prompt",
            "blank",
            "--tools",
            "read",
            "--mcp",
            "blender",
            "--prompt",
            PROMPT,
        ])
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .expect("Shodan starts");
    for _ in RESPONSES {
        receive_request(&mut requests).await;
    }
    let output = tokio::time::timeout(
        std::time::Duration::from_secs(10),
        process.wait_with_output(),
    )
    .await
    .expect("Shodan exits promptly")
    .expect("Shodan exits");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let directory = super::responses_recording::get_session_recording_directory(home.path())
        .join("mcp/blender");
    let paths: Vec<_> = std::fs::read_dir(directory)
        .expect("MCP recordings exist")
        .map(|entry| entry.expect("recording entry exists").path())
        .collect();
    assert_eq!(paths.len(), 1);
    let actual = std::fs::read_to_string(&paths[0]).expect("the recording can be read");
    let expected = std::fs::read_to_string(transcript).expect("the transcript can be read");
    let parse = |contents: &str| {
        contents
            .lines()
            .map(|line| {
                serde_json::from_str::<serde_json::Value>(line)
                    .expect("each transcript line is JSON")
            })
            .collect::<Vec<_>>()
    };
    let actual = parse(&actual);
    let expected = parse(&expected);
    assert_eq!(actual.len(), expected.len());
    for (index, (actual, expected)) in actual.iter().zip(&expected).enumerate() {
        assert!(
            actual == expected,
            "MCP message {index} differs from the original recording"
        );
    }
}
