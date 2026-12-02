use super::{
    CapturedRequest, RecordedProvider, create_openai_home, read_bottom_line, read_history,
    receive_request, run_test_application, send_response_bytes,
};
use std::{fs, path::Path};

pub async fn send_scenario_response(
    request: &CapturedRequest,
    scenario: &str,
    response_number: usize,
) {
    let directory = Path::new("tests/features/fixtures/llama/tools").join(scenario);
    let path = directory.join(format!("response-{response_number}.txt"));
    let response =
        fs::read_to_string(&path).expect("the scenario has a recorded provider response");
    send_response_bytes(request, &response).await;
}
pub async fn run_recorded_tool_call(tool: &str, recording: &str) -> String {
    let (address, mut requests) = RecordedProvider::new().start_openai().await;
    let home = create_openai_home(&address);
    let settings = shodan::settings::build_settings(home.path().to_owned(), Vec::new())
        .expect("settings can be built");
    let application = run_test_application(settings);
    application.send_message("Run the requested tool.");
    let request = receive_request(&mut requests).await;
    send_response_bytes(&request, recording).await;
    let request = receive_request(&mut requests).await;
    let input = request.body["input"].as_array().expect("input is an array");
    let call = input
        .iter()
        .find(|item| item["type"] == "function_call" && item["name"] == tool)
        .expect("the model called the tool");
    input
        .iter()
        .find(|item| item["type"] == "function_call_output" && item["call_id"] == call["call_id"])
        .expect("the model receives the result")["output"]
        .as_str()
        .expect("the result is text")
        .to_owned()
}

pub async fn run_tool_scenario(
    scenario: &str,
    tool: &str,
    prompt: &str,
    expected_screen: &str,
) -> (String, ratatui::buffer::Buffer) {
    let (address, mut requests) = RecordedProvider::new().start_openai().await;
    let home = create_openai_home(&address);
    let settings = shodan::settings::build_settings(home.path().to_owned(), Vec::new())
        .expect("settings can be built");
    let mut application = run_test_application(settings);
    if tool == "write" {
        application.press_key(crossterm::event::KeyCode::Tab);
    }
    application.send_message(prompt);
    let request = receive_request(&mut requests).await;
    let directory = Path::new("tests/features/fixtures/openai/tools").join(scenario);
    let response =
        fs::read_to_string(directory.join("response-1.txt")).expect("tool call was recorded");
    send_response_bytes(&request, &response).await;
    let request = receive_request(&mut requests).await;
    let input = request.body["input"].as_array().expect("input is an array");
    let call = input
        .iter()
        .find(|item| item["type"] == "function_call" && item["name"] == tool)
        .expect("tool was called");
    let output = input
        .iter()
        .find(|item| item["type"] == "function_call_output" && item["call_id"] == call["call_id"])
        .expect("model receives the result")["output"]
        .as_str()
        .expect("result is text")
        .to_owned();
    let screen = application
        .wait_for_screen(|screen| read_history(screen).contains(expected_screen))
        .await;
    let response =
        fs::read_to_string(directory.join("response-2.txt")).expect("model response was recorded");
    let response_text = response
        .lines()
        .filter_map(|line| line.strip_prefix("data: "))
        .filter_map(|line| serde_json::from_str::<serde_json::Value>(line).ok())
        .find(|event| event["type"] == "response.output_text.done")
        .expect("recording contains model response")["text"]
        .as_str()
        .expect("model response is text")
        .to_owned();
    let expected_response = response_text
        .split_whitespace()
        .take(2)
        .collect::<Vec<_>>()
        .join(" ")
        .replace('`', "");
    send_response_bytes(&request, &response).await;
    application
        .wait_for_screen(|screen| {
            read_history(screen).contains(&expected_response)
                && read_bottom_line(screen).contains('⏱')
        })
        .await;
    (output, screen)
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
        .filter(|&row| screen[(0, row)].bg != ratatui::style::Color::Rgb(49, 45, 53))
        .map(|row| {
            (0..screen.area.width)
                .map(|column| screen[(column, row)].symbol())
                .collect::<String>()
        })
        .collect::<Vec<_>>()
        .join("\n")
}
