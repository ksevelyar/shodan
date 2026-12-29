use super::CapturedRequest;
use std::{fs, path::Path};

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

pub async fn wait_for_process_id(path: &Path) -> u32 {
    let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(5);
    loop {
        if let Ok(content) = tokio::fs::read_to_string(path).await
            && let Ok(process_id) = content.trim().parse()
        {
            return process_id;
        }
        assert!(tokio::time::Instant::now() < deadline, "the process starts");
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
}

pub async fn wait_for_process_exit(process_id: u32) {
    let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(5);
    loop {
        let output = tokio::process::Command::new("ps")
            .args(["-p", &process_id.to_string(), "-o", "stat="])
            .output()
            .await
            .expect("the process status can be queried");
        if !output.status.success()
            || String::from_utf8_lossy(&output.stdout)
                .trim()
                .starts_with('Z')
        {
            return;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "the process keeps running"
        );
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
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
