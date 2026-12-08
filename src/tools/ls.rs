use std::{io, path::Path};

pub(super) fn describe() -> serde_json::Value {
    serde_json::json!({"type":"function","function":{"name":"ls","description":"List directory contents.","parameters":{"type":"object","properties":{"path":{"type":"string","description":"Directory path, defaults to current directory"}}}}})
}

pub(super) async fn list_directory(path: &Path) -> io::Result<String> {
    let mut directory = tokio::fs::read_dir(path).await?;
    let mut entries = Vec::new();
    while let Some(entry) = directory.next_entry().await? {
        let mut name = entry.file_name().to_string_lossy().into_owned();
        if entry.metadata().await?.is_dir() {
            name.push('/');
        }
        entries.push(name);
    }
    entries.sort();
    let entry_limit = 200;
    let byte_limit = 20 * 1024;
    let mut output = String::new();
    for (index, entry) in entries.iter().enumerate() {
        let separator_length = usize::from(!output.is_empty());
        if index == entry_limit || output.len() + separator_length + entry.len() > byte_limit {
            if !output.is_empty() {
                output.push('\n');
            }
            output.push_str("[results truncated]");
            break;
        }
        if !output.is_empty() {
            output.push('\n');
        }
        output.push_str(entry);
    }
    Ok(output)
}
