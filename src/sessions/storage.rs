use std::{
    fs,
    io::{self, Write},
    path::{Component, Path, PathBuf},
};

use super::SessionRecord;

pub(super) fn get_directory(state_directory: &Path, working_directory: &Path) -> PathBuf {
    let mut directory = state_directory.join("sessions");
    for component in working_directory.components() {
        if let Component::Normal(part) = component {
            directory.push(part);
        }
    }
    directory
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

pub(super) fn read_session(path: &Path) -> io::Result<Vec<SessionRecord>> {
    let contents = fs::read(path)?;
    let complete_length = contents
        .iter()
        .rposition(|byte| *byte == b'\n')
        .map_or(0, |position| position + 1);
    if complete_length == 0 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "session is empty",
        ));
    }
    let records = contents[..complete_length - 1]
        .split(|byte| *byte == b'\n')
        .map(|line| {
            serde_json::from_slice(line)
                .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))
        })
        .collect::<io::Result<Vec<SessionRecord>>>()?;
    if !matches!(records.first(), Some(SessionRecord::SystemMessage { .. })) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "session has no system message",
        ));
    }
    let mut has_user_message = false;
    for record in &records[1..] {
        match record {
            SessionRecord::SystemMessage { .. } => {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "session has multiple system messages",
                ));
            }
            SessionRecord::UserMessage { content, .. } => {
                if content.is_empty()
                    || content.iter().any(|message| {
                        !matches!(
                            message,
                            crate::agent::Message::Text(_) | crate::agent::Message::Image(_)
                        )
                    })
                {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidData,
                        "session has invalid user messages",
                    ));
                }
                has_user_message = true;
            }
            SessionRecord::ApplicationError { .. } => {}
            _ if !has_user_message => {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "session activity precedes its first user message",
                ));
            }
            _ => {}
        }
    }
    if !has_user_message {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "session has no user message",
        ));
    }
    if complete_length != contents.len() {
        fs::OpenOptions::new()
            .write(true)
            .open(path)?
            .set_len(complete_length as u64)?;
    }
    Ok(records)
}

pub(super) fn write_initial_session(
    path: &Path,
    history: &[SessionRecord],
    user_message: &SessionRecord,
) -> io::Result<()> {
    let mut contents = Vec::new();
    for record in history.iter().chain(std::iter::once(user_message)) {
        serde_json::to_writer(&mut contents, record)?;
        contents.push(b'\n');
    }
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)?;
    if let Err(error) = file.write_all(&contents) {
        drop(file);
        fs::remove_file(path)?;
        return Err(error);
    }
    Ok(())
}

pub(super) fn write_session(path: &Path, record: &SessionRecord) -> io::Result<()> {
    let mut contents = serde_json::to_vec(record)?;
    contents.push(b'\n');
    let mut file = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)?;
    file.write_all(&contents)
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
        let identifier = time::OffsetDateTime::now_local()
            .map_err(io::Error::other)?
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
