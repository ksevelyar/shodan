use tokio::io::AsyncWriteExt;

pub(crate) async fn copy_to_clipboard(text: &str, command: Option<&[String]>) -> bool {
    let automatic_command = if std::env::var_os("WAYLAND_DISPLAY").is_some() {
        vec!["wl-copy".to_owned()]
    } else if std::env::var_os("DISPLAY").is_some() {
        vec![
            "xclip".to_owned(),
            "-selection".to_owned(),
            "clipboard".to_owned(),
        ]
    } else {
        Vec::new()
    };
    let command = command.unwrap_or(&automatic_command);
    let Some((program, arguments)) = command.split_first() else {
        return false;
    };
    let child = tokio::process::Command::new(program)
        .args(arguments)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .kill_on_drop(true)
        .spawn();
    let Ok(mut child) = child else {
        return false;
    };
    let Some(mut input) = child.stdin.take() else {
        return false;
    };
    if input.write_all(text.as_bytes()).await.is_err() {
        return false;
    }
    drop(input);
    matches!(tokio::time::timeout(std::time::Duration::from_secs(2), child.wait()).await, Ok(Ok(status)) if status.success())
}
