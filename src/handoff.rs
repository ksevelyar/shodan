use std::{
    fs::{self, OpenOptions},
    io::{self, Write},
    path::{Path, PathBuf},
};

const DEFAULT_REQUEST: &str = "Write a concise handoff for a new session. Include the current goal, progress, relevant context, and next steps. Exclude information already in AGENTS.md and discarded ideas.\n";

fn path(home_directory: &Path) -> PathBuf {
    home_directory.join(".shodan/handoff.md")
}

pub(crate) fn create(home_directory: &Path) -> io::Result<()> {
    match OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path(home_directory))
    {
        Ok(mut file) => file.write_all(DEFAULT_REQUEST.as_bytes()),
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => Ok(()),
        Err(error) => Err(error),
    }
}

pub(crate) fn read(home_directory: &Path) -> io::Result<String> {
    fs::read_to_string(path(home_directory))
}
