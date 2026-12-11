use super::{CapturedRequest, send_response_bytes};
use std::{fs, path::Path};

pub async fn send_scenario_response(
    request: &CapturedRequest,
    scenario: &str,
    response_number: usize,
) {
    let path = Path::new("tests/features/fixtures")
        .join(scenario)
        .join("llama/v1-chat-completions")
        .join(format!("{response_number:04}.response.txt"));
    let response =
        fs::read_to_string(&path).expect("the scenario has a recorded provider response");
    send_response_bytes(request, &response).await;
}
pub fn get_tool_output<'request>(
    request: &'request CapturedRequest,
    tool: &str,
) -> &'request serde_json::Value {
    let input = request.body["input"].as_array().expect("input is an array");
    let call = input
        .iter()
        .rev()
        .find(|item| item["type"] == "function_call" && item["name"] == tool)
        .expect("the model called the tool");
    &input
        .iter()
        .find(|item| item["type"] == "function_call_output" && item["call_id"] == call["call_id"])
        .expect("the model receives the result")["output"]
}

pub fn prepare_scenario(directory: &str, scenario: &str) -> std::path::PathBuf {
    let path = Path::new("target").join(directory).join(scenario);
    if path.exists() {
        fs::remove_dir_all(&path).expect("previous scenario can be removed");
    }
    fs::create_dir_all(&path).expect("scenario directory can be created");
    path
}

pub fn read_tool_history(screen: &ratatui::buffer::Buffer) -> String {
    (0..screen.area.height.saturating_sub(4))
        .map(|row| {
            (0..screen.area.width)
                .map(|column| screen[(column, row)].symbol())
                .collect::<String>()
        })
        .collect::<Vec<_>>()
        .join("\n")
}

async fn is_process_running(command_pattern: &str) -> bool {
    tokio::process::Command::new("pgrep")
        .arg("-f")
        .arg(command_pattern)
        .output()
        .await
        .expect("the process list can be queried")
        .status
        .success()
}

pub async fn wait_for_tool_process_start(command_pattern: &str) {
    let start_timeout = std::time::Duration::from_secs(5);
    let deadline = tokio::time::Instant::now() + start_timeout;
    while tokio::time::Instant::now() < deadline {
        if is_process_running(command_pattern).await {
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    panic!("the command never started running: {command_pattern}");
}

pub async fn wait_for_tool_process_death(command_pattern: &str) {
    let death_timeout = std::time::Duration::from_secs(5);
    let deadline = tokio::time::Instant::now() + death_timeout;
    while tokio::time::Instant::now() < deadline {
        if !is_process_running(command_pattern).await {
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    panic!("the aborted command keeps running: {command_pattern}");
}
