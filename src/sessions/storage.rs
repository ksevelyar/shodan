use std::{
    fs,
    io::{self, Write},
    path::{Component, Path, PathBuf},
};

use serde::{Deserialize, Serialize};

use super::{Message, Statistics};

#[derive(Serialize, Deserialize)]
pub(super) struct SessionSnapshot {
    pub system_prompt: String,
    pub model: String,
    pub provider: String,
    pub messages: Vec<Message>,
    #[serde(default)]
    pub statistics: Statistics,
}

pub(super) fn get_directory(home_directory: &Path) -> io::Result<PathBuf> {
    let mut directory = home_directory.join(".shodan/sessions");
    for component in std::env::current_dir()?.components() {
        if let Component::Normal(part) = component {
            directory.push(part);
        }
    }
    Ok(directory)
}

pub(super) fn select_session(directory: &Path, number: usize) -> io::Result<PathBuf> {
    let mut sessions = match fs::read_dir(directory) {
        Ok(entries) => entries.collect::<Result<Vec<_>, _>>()?,
        Err(error) if error.kind() == io::ErrorKind::NotFound => Vec::new(),
        Err(error) => return Err(error),
    };
    sessions.retain(|entry| {
        entry
            .path()
            .extension()
            .is_some_and(|extension| extension == "jsonl")
            && entry
                .path()
                .file_stem()
                .and_then(|name| name.to_str())
                .is_some_and(is_session_identifier)
            && entry.file_type().is_ok_and(|kind| kind.is_file())
    });
    let mut ordered = sessions
        .into_iter()
        .map(|entry| Ok((entry.metadata()?.modified()?, entry.path())))
        .collect::<io::Result<Vec<_>>>()?;
    ordered.sort_unstable_by(|left, right| right.cmp(left));
    ordered
        .into_iter()
        .nth(number)
        .map(|(_, path)| path)
        .ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::NotFound,
                format!("session {number} is unavailable in {}", directory.display()),
            )
        })
}

pub(super) fn read_session(path: &Path) -> io::Result<SessionSnapshot> {
    let contents = fs::read_to_string(path)?;
    let last = contents
        .lines()
        .last()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "session is empty"))?;
    serde_json::from_str(last).map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))
}

pub(super) fn write_session(path: &Path, snapshot: &SessionSnapshot) -> io::Result<()> {
    let directory = path.parent().ok_or_else(|| {
        io::Error::new(io::ErrorKind::InvalidInput, "session path has no directory")
    })?;
    fs::create_dir_all(directory)?;
    let mut file = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)?;
    serde_json::to_writer(&mut file, snapshot)?;
    writeln!(file)
}

fn is_session_identifier(identifier: &str) -> bool {
    let bytes = identifier.as_bytes();
    bytes.len() == 21
        && bytes
            .iter()
            .enumerate()
            .all(|(position, byte)| match position {
                2 | 5 | 11 | 14 | 17 => *byte == b'-',
                8 => *byte == b'_',
                _ => byte.is_ascii_digit(),
            })
}

pub(super) async fn create_session(directory: &Path) -> io::Result<(PathBuf, fs::File)> {
    fs::create_dir_all(directory)?;
    let format = time::macros::format_description!(
        "[year repr:last_two]-[month]-[day]_[hour]-[minute]-[second]-[subsecond digits:3]"
    );
    let maximum_attempts = 3;
    let retry_delay = std::time::Duration::from_millis(2);
    for attempt in 0..maximum_attempts {
        let identifier = time::OffsetDateTime::now_utc()
            .format(format)
            .map_err(io::Error::other)?;
        let session_path = directory.join(format!("{identifier}.jsonl"));
        let lock_path = directory.join(format!("{identifier}.lock"));
        match fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create_new(true)
            .open(&lock_path)
        {
            Ok(file) => {
                file.try_lock().map_err(io::Error::other)?;
                if !session_path.try_exists()? {
                    return Ok((session_path, file));
                }
                if attempt + 1 == maximum_attempts {
                    return Err(io::Error::new(
                        io::ErrorKind::AlreadyExists,
                        format!(
                            "Cannot create a unique session: {} already exists",
                            session_path.display()
                        ),
                    ));
                }
                drop(file);
                tokio::time::sleep(retry_delay).await;
            }
            Err(error)
                if error.kind() == io::ErrorKind::AlreadyExists
                    && attempt + 1 < maximum_attempts =>
            {
                tokio::time::sleep(retry_delay).await;
            }
            Err(error) => {
                return Err(io::Error::new(
                    error.kind(),
                    format!("Cannot create session {}: {error}", session_path.display()),
                ));
            }
        }
    }
    Err(io::Error::other("Cannot create a unique session"))
}

pub(super) fn lock_session(path: &Path) -> io::Result<fs::File> {
    let lock_path = path.with_extension("lock");
    let file = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(&lock_path)?;
    match file.try_lock() {
        Ok(()) => Ok(file),
        Err(fs::TryLockError::WouldBlock) => Err(io::Error::new(
            io::ErrorKind::WouldBlock,
            format!(
                "Session {} is locked by another Shodan process",
                path.display()
            ),
        )),
        Err(fs::TryLockError::Error(error)) => Err(error),
    }
}
