use std::{ffi::OsStr, fs};

pub(super) async fn edit_input(editor: &OsStr, input: &str) -> Result<String, String> {
    let directory =
        tempfile::tempdir().map_err(|error| format!("Cannot create editor file: {error}"))?;
    let path = directory.path().join("message.txt");
    fs::write(&path, input).map_err(|error| format!("Cannot write editor file: {error}"))?;
    let status = tokio::process::Command::new(editor)
        .arg(&path)
        .status()
        .await
        .map_err(|error| format!("Cannot start editor: {error}"))?;
    if !status.success() {
        return Err(format!("Editor exited unsuccessfully: {status}"));
    }
    let text =
        fs::read_to_string(&path).map_err(|error| format!("Cannot read editor file: {error}"))?;
    Ok(text.trim_end_matches('\n').to_owned())
}
