use std::{fmt::Write as _, io, path::PathBuf, process::Stdio, sync::OnceLock};
use tokio::{
    io::{AsyncRead, AsyncReadExt, AsyncWriteExt},
    process::Command,
    time::{Duration, Instant, timeout_at},
};

const OUTPUT_LIMIT: usize = 20 * 1024;
pub(crate) const DEFAULT_TIMEOUT_SECONDS: u64 = 180;
pub(super) const MAXIMUM_TIMEOUT_SECONDS: u64 = 3600;

pub(super) fn describe() -> serde_json::Value {
    serde_json::json!({"type":"function","function":{"name":"bash","description":"Run a bash command.","parameters":{"type":"object","properties":{"command":{"type":"string","description":"Command to run"},"timeout":{"type":"integer","minimum":1,"maximum":MAXIMUM_TIMEOUT_SECONDS,"default":DEFAULT_TIMEOUT_SECONDS,"description":"Timeout in seconds (default 180, maximum 3600)"}},"required":["command"]}}})
}

pub(super) async fn run_command(
    command: &str,
    working_directory: &std::path::Path,
    timeout: u64,
) -> io::Result<(String, bool)> {
    let (writer, reader) = tokio::net::unix::pipe::pipe()?;
    let standard_output = writer.into_blocking_fd()?;
    let standard_error = standard_output.try_clone()?;
    let mut process = Command::new("bash");
    process.current_dir(working_directory);
    let mut child = process
        .arg("-c")
        .arg(command)
        .stdout(Stdio::from(standard_output))
        .stderr(Stdio::from(standard_error))
        .kill_on_drop(true)
        .process_group(0)
        .spawn()?;
    drop(process);
    let mut process_group = ProcessGroup {
        process_id: child.id(),
    };
    let deadline = Instant::now() + Duration::from_secs(timeout);
    let (captured, mut log, output_timed_out) =
        read_limited(reader, deadline, &mut process_group).await?;
    let status = if output_timed_out {
        None
    } else {
        timeout_at(deadline, child.wait()).await.ok().transpose()?
    };
    if status.is_none() {
        process_group.kill();
        child.wait().await?;
    }
    let mut output = String::from_utf8_lossy(&captured).into_owned();
    if output.len() > OUTPUT_LIMIT {
        if log.is_none() {
            let (mut temporary_log, mut file) = create_log().await?;
            file.write_all(&captured).await?;
            file.flush().await?;
            log = Some(temporary_log.take_path());
        }
        let mut start = output.len() - OUTPUT_LIMIT;
        while !output.is_char_boundary(start) {
            start += 1;
        }
        output.drain(..start);
    }
    if let Some(log) = log {
        write!(output, "\n[output truncated; full log: {}]", log.display())
            .expect("writing to a string succeeds");
    }
    if status.is_none() {
        write!(output, "\nCommand timed out after {timeout} seconds")
            .expect("writing to a string succeeds");
    } else if let Some(status) = status.filter(|status| !status.success()) {
        let exit_description = match status.code() {
            Some(code) => format!("exit code {code}"),
            None => "a signal".to_owned(),
        };
        write!(output, "\nCommand failed with {exit_description}")
            .expect("writing to a string succeeds");
    }
    Ok((output, status.is_some_and(|status| status.success())))
}

pub(super) fn strip_ansi_styles(content: &str) -> String {
    static COLORS: OnceLock<regex::Regex> = OnceLock::new();
    COLORS
        .get_or_init(|| regex::Regex::new(r"\x1b\[[0-9;:]*m").expect("color pattern is valid"))
        .replace_all(content, "")
        .into_owned()
}

async fn read_limited(
    mut stream: impl AsyncRead + Unpin,
    deadline: Instant,
    process_group: &mut ProcessGroup,
) -> io::Result<(Vec<u8>, Option<PathBuf>, bool)> {
    let line_limit = 1000;
    let mut output = Vec::new();
    let mut log: Option<(TemporaryLog, tokio::fs::File)> = None;
    let mut buffer = [0u8; 4096];
    let mut timed_out = false;
    let mut read_deadline = deadline;
    loop {
        let read = if Instant::now() >= read_deadline {
            None
        } else {
            timeout_at(read_deadline, stream.read(&mut buffer))
                .await
                .ok()
        };
        let read = match read {
            Some(read) => read?,
            None if !timed_out => {
                timed_out = true;
                process_group.kill();
                read_deadline = Instant::now() + Duration::from_millis(200);
                continue;
            }
            None => 0,
        };
        if read == 0 {
            if let Some((mut log, mut file)) = log {
                file.flush().await?;
                return Ok((output, Some(log.take_path()), timed_out));
            }
            return Ok((output, None, timed_out));
        }
        if let Some((_, file)) = &mut log {
            file.write_all(&buffer[..read]).await?;
        }
        output.extend_from_slice(&buffer[..read]);
        let mut start = output.len().saturating_sub(OUTPUT_LIMIT);
        while start > 0 && start < output.len() && output[start] & 0b1100_0000 == 0b1000_0000 {
            start += 1;
        }
        let line_count = output[start..].split(|byte| *byte == b'\n').count() - 1
            + usize::from(output.last().is_some_and(|byte| *byte != b'\n'));
        let mut excess_lines = line_count.saturating_sub(line_limit);
        while excess_lines > 0 {
            let next_line = output[start..]
                .iter()
                .position(|byte| *byte == b'\n')
                .expect("excess lines contain a newline");
            start += next_line + 1;
            excess_lines -= 1;
        }
        if start > 0 {
            if log.is_none() {
                let (temporary_log, mut file) = create_log().await?;
                file.write_all(&output).await?;
                log = Some((temporary_log, file));
            }
            output.drain(..start);
        }
    }
}

async fn create_log() -> io::Result<(TemporaryLog, tokio::fs::File)> {
    let path = std::env::temp_dir().join(format!("shodan-{}.log", uuid::Uuid::new_v4()));
    let file = tokio::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&path)
        .await?;
    Ok((TemporaryLog(Some(path)), file))
}

struct TemporaryLog(Option<PathBuf>);

impl TemporaryLog {
    fn take_path(&mut self) -> PathBuf {
        self.0.take().expect("the log has a path")
    }
}

impl Drop for TemporaryLog {
    fn drop(&mut self) {
        if let Some(path) = &self.0 {
            let _ = std::fs::remove_file(path);
        }
    }
}

struct ProcessGroup {
    process_id: Option<u32>,
}

impl ProcessGroup {
    fn kill(&mut self) {
        if let Some(process_id) = self.process_id.take() {
            let _ = std::process::Command::new("kill")
                .arg("-9")
                .arg(format!("-{process_id}"))
                .stderr(Stdio::null())
                .status();
        }
    }
}

impl Drop for ProcessGroup {
    fn drop(&mut self) {
        self.kill();
    }
}
