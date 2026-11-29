use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{self, BufRead, Write};
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

type ReplayResult<T> = Result<T, Box<dyn std::error::Error>>;

fn read_recording(path: &Path) -> ReplayResult<Vec<Value>> {
    io::BufReader::new(File::open(path)?)
        .lines()
        .map(|line| Ok(serde_json::from_str(&line?)?))
        .collect()
}

fn send_message(message: &Value) -> ReplayResult<()> {
    let stdout = io::stdout();
    let mut output = stdout.lock();
    serde_json::to_writer(&mut output, message)?;
    writeln!(output)?;
    output.flush()?;
    Ok(())
}

fn replay_scene(recording: &[Value], request_path: &Path) -> ReplayResult<()> {
    let mut request_file = File::create(request_path)?;
    for line in io::stdin().lock().lines() {
        let request: Value = serde_json::from_str(&line?)?;
        serde_json::to_writer(&mut request_file, &request)?;
        writeln!(request_file)?;
        request_file.flush()?;
        let method = request["method"].as_str().ok_or("Missing MCP method")?;
        let response_index = match method {
            "notifications/initialized" => continue,
            "initialize" => 1,
            "tools/list" => 4,
            "tools/call" => {
                if request["params"]["name"] != "get_scene_info"
                    || request["params"]["arguments"] != json!({})
                {
                    return Err(format!("Unexpected MCP tool call: {request}").into());
                }
                6
            }
            _ => return Err(format!("Unexpected MCP request: {method}").into()),
        };
        let mut response = recording
            .get(response_index)
            .ok_or("Missing recorded response")?
            .clone();
        response["id"] = request.get("id").ok_or("Missing MCP request ID")?.clone();
        send_message(&response)?;
    }
    Ok(())
}

struct TranscriptReplay<'a> {
    recording: &'a [Value],
    status_path: &'a Path,
    position: usize,
    identifiers: HashMap<String, Value>,
    requests: Vec<Value>,
}

impl TranscriptReplay<'_> {
    fn save_status(&self, error: Option<&str>) -> ReplayResult<()> {
        let mut temporary_path = self.status_path.as_os_str().to_owned();
        temporary_path.push(".tmp");
        let temporary_path = PathBuf::from(temporary_path);
        let status = json!({"position": self.position, "total": self.recording.len(), "error": error, "requests": self.requests});
        fs::write(&temporary_path, serde_json::to_vec(&status)?)?;
        fs::rename(temporary_path, self.status_path)?;
        Ok(())
    }

    fn run(&mut self) -> ReplayResult<()> {
        let stdin = io::stdin();
        let mut input = stdin.lock().lines();
        while self.position < self.recording.len() {
            let entry = &self.recording[self.position];
            let message = entry.get("message").ok_or("Missing transcript message")?;
            match entry["direction"].as_str() {
                Some("client_to_server") => {
                    let line = input.next().ok_or_else(|| {
                        format!("MCP connection closed before message {}", self.position)
                    })??;
                    let received: Value = serde_json::from_str(&line)?;
                    self.requests.push(received.clone());
                    let mut expected = message
                        .as_object()
                        .ok_or("Expected message is not an object")?
                        .clone();
                    let mut actual = received
                        .as_object()
                        .ok_or("Received message is not an object")?
                        .clone();
                    if expected.contains_key("method") && expected.contains_key("id") {
                        let identifier = expected.remove("id").expect("request identifier exists");
                        let actual_identifier = actual.remove("id").ok_or_else(|| {
                            format!("Missing request ID at message {}", self.position)
                        })?;
                        self.identifiers
                            .insert(serde_json::to_string(&identifier)?, actual_identifier);
                    }
                    if expected != actual {
                        return Err(format!(
                            "MCP message {} mismatch: expected {expected:?}, received {actual:?}",
                            self.position
                        )
                        .into());
                    }
                }
                Some("server_to_client") => {
                    let mut outgoing = message.clone();
                    let object = outgoing
                        .as_object_mut()
                        .ok_or("Outgoing message is not an object")?;
                    if object.contains_key("id") && !object.contains_key("method") {
                        let identifier = serde_json::to_string(&object["id"])?;
                        object.insert(
                            "id".to_owned(),
                            self.identifiers
                                .get(&identifier)
                                .ok_or("Unknown response ID")?
                                .clone(),
                        );
                    }
                    send_message(&outgoing)?;
                }
                _ => {
                    return Err(format!(
                        "Unknown MCP direction at message {}: {}",
                        self.position, entry["direction"]
                    )
                    .into());
                }
            }
            self.position += 1;
            self.save_status(None)?;
        }
        if let Some(line) = input.next() {
            let received: Value = serde_json::from_str(&line?)?;
            self.requests.push(received.clone());
            return Err(format!("Unexpected MCP message after transcript: {received}").into());
        }
        Ok(())
    }
}

fn main() -> ReplayResult<()> {
    let mut arguments = std::env::args_os().skip(1);
    let mode = arguments.next().ok_or("Missing replay mode")?;
    let recording_path = PathBuf::from(arguments.next().ok_or("Missing recording path")?);
    let output_path = PathBuf::from(arguments.next().ok_or("Missing output path")?);
    if arguments.next().is_some() {
        return Err("Unexpected arguments".into());
    }
    let recording = read_recording(&recording_path)?;
    if mode == "scene" {
        replay_scene(&recording, &output_path)
    } else if mode == "transcript" {
        let mut replay = TranscriptReplay {
            recording: &recording,
            status_path: &output_path,
            position: 0,
            identifiers: HashMap::new(),
            requests: Vec::new(),
        };
        replay.save_status(None)?;
        let result = replay.run();
        if let Err(error) = &result {
            replay.save_status(Some(&error.to_string()))?;
        }
        result
    } else {
        Err("Unknown replay mode".into())
    }
}
