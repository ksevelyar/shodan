use crossterm::event::{KeyCode, KeyModifiers, MouseButton, MouseEventKind};
use ratatui::{
    buffer::{Buffer, Cell},
    layout::Rect,
    style::{Color, Modifier},
};
use std::{
    io::{Read, Write},
    time::Duration,
};
use tokio::{sync::watch, time::timeout};

fn capture_terminal_frames(
    mut reader: Box<dyn Read + Send>,
    sender: &watch::Sender<Buffer>,
    output: &watch::Sender<Vec<u8>>,
    ready: std::sync::mpsc::Sender<()>,
    width: u16,
    height: u16,
) {
    const FRAME_END: &[u8] = b"\x1b[?2026l";
    let mut parser = vt100::Parser::new(
        std::num::NonZeroU16::new(height).expect("height"),
        std::num::NonZeroU16::new(width).expect("width"),
        0,
    );
    let mut pending = Vec::new();
    let mut bytes = [0; 8192];
    let mut ready = Some(ready);
    while let Ok(size) = reader.read(&mut bytes) {
        if size == 0 {
            break;
        }
        output.send_modify(|captured| {
            captured.extend_from_slice(&bytes[..size]);
            if captured.len() > 65536 {
                captured.drain(..captured.len() - 65536);
            }
        });
        pending.extend_from_slice(&bytes[..size]);
        while let Some(index) = pending
            .windows(FRAME_END.len())
            .position(|window| window == FRAME_END)
        {
            let end = index + FRAME_END.len();
            parser.process(&pending[..end]);
            pending.drain(..end);
            let screen = parser.screen();
            let mut buffer = Buffer::empty(Rect::new(0, 0, width, height));
            for row in 0..height {
                for column in 0..width {
                    let source = screen.cell(row, column).expect("cell");
                    let cell = &mut buffer[(column, row)];
                    if source.has_contents() {
                        cell.set_symbol(source.contents());
                    }
                    cell.fg = convert_color(source.fgcolor());
                    cell.bg = convert_color(source.bgcolor());
                    if source.bold() {
                        cell.modifier.insert(Modifier::BOLD);
                    }
                    if source.italic() {
                        cell.modifier.insert(Modifier::ITALIC);
                    }
                    if source.underline() {
                        cell.modifier.insert(Modifier::UNDERLINED);
                    }
                    if source.dim() {
                        cell.modifier.insert(Modifier::DIM);
                    }
                    if source.inverse() {
                        cell.modifier.insert(Modifier::REVERSED);
                    }
                }
            }
            sender.send_replace(buffer);
            if let Some(ready) = ready.take() {
                let _ = ready.send(());
            }
        }
    }
}

pub struct TestApplication {
    input: Option<std::sync::mpsc::Sender<Vec<u8>>>,
    frames: watch::Receiver<Buffer>,
    output: watch::Receiver<Vec<u8>>,
    child: Box<dyn portable_pty::Child + Send + Sync>,
    clock_listener: Option<tokio::net::TcpListener>,
    clock_connection: Option<tokio::net::TcpStream>,
    home_directory: std::path::PathBuf,
}

pub struct TestApplicationBuilder {
    home_directory: std::path::PathBuf,
    arguments: Vec<String>,
    clipboard_command: Option<Vec<String>>,
    width: u16,
    height: u16,
    working_directory: Option<std::path::PathBuf>,
    environment: Vec<(std::ffi::OsString, Option<std::ffi::OsString>)>,
    simulated_time: bool,
}

pub fn build_test_app(home_directory: &std::path::Path) -> TestApplicationBuilder {
    TestApplicationBuilder {
        home_directory: home_directory.to_owned(),
        arguments: Vec::new(),
        clipboard_command: None,
        width: 120,
        height: 24,
        working_directory: None,
        environment: Vec::new(),
        simulated_time: false,
    }
}

impl TestApplicationBuilder {
    pub fn with_simulated_time(mut self) -> Self {
        self.simulated_time = true;
        self
    }

    pub fn with_working_directory(mut self, directory: &std::path::Path) -> Self {
        self.working_directory = Some(directory.to_owned());
        self
    }
    pub fn with_environment(
        mut self,
        key: impl AsRef<std::ffi::OsStr>,
        value: Option<&std::ffi::OsStr>,
    ) -> Self {
        self.environment.push((
            key.as_ref().to_owned(),
            value.map(std::ffi::OsStr::to_owned),
        ));
        self
    }

    pub fn with_arguments(mut self, arguments: &[&str]) -> Self {
        self.arguments
            .extend(arguments.iter().map(|argument| (*argument).to_owned()));
        self
    }

    pub fn with_system_prompt(self, name: &str) -> Self {
        self.with_arguments(&["--system-prompt", name])
    }

    pub fn with_terminal_size(mut self, width: u16, height: u16) -> Self {
        self.width = width;
        self.height = height;
        self
    }

    pub fn build_clipboard_command(mut self, command: Vec<String>) -> Self {
        self.clipboard_command = Some(command);
        self
    }

    pub fn run(self) -> TestApplication {
        let home_directory = self.home_directory;
        if let Some(command) = self.clipboard_command {
            let path = home_directory.join(".shodan/settings.json");
            if !path.exists() {
                super::settings::build_app_snapshot(&home_directory)
                    .build_llama("http://127.0.0.1:8080")
                    .write()
                    .expect("test configuration can be written");
            }
            let mut settings: serde_json::Value = serde_json::from_slice(
                &std::fs::read(&path).expect("test configuration can be read"),
            )
            .expect("test configuration is valid");
            settings["clipboard_command"] = serde_json::json!(command);
            std::fs::write(&path, settings.to_string()).expect("test configuration can be written");
        }
        let mut arguments = vec![
            "--state".to_owned(),
            home_directory.join(".shodan").display().to_string(),
        ];
        arguments.extend(self.arguments);
        let terminal = portable_pty::native_pty_system()
            .openpty(portable_pty::PtySize {
                rows: self.height,
                cols: self.width,
                pixel_width: 0,
                pixel_height: 0,
            })
            .expect("terminal opens");
        let mut command = portable_pty::CommandBuilder::new(env!("CARGO_BIN_EXE_shdn"));
        command.args(arguments);
        command.env("TERM", "xterm-256color");
        command.cwd(std::env::current_dir().expect("working directory is available"));
        if let Some(directory) = self.working_directory {
            command.cwd(directory);
        }
        for (key, value) in self.environment {
            if let Some(value) = value {
                command.env(key, value);
            } else {
                command.env_remove(key);
            }
        }
        let clock_listener = if self.simulated_time {
            let listener =
                std::net::TcpListener::bind("127.0.0.1:0").expect("clock listener binds");
            listener
                .set_nonblocking(true)
                .expect("clock listener is nonblocking");
            command.env(
                "SHODAN_TEST_CLOCK",
                listener.local_addr().expect("clock address").to_string(),
            );
            Some(tokio::net::TcpListener::from_std(listener).expect("clock listener is available"))
        } else {
            command.env_remove("SHODAN_TEST_CLOCK");
            None
        };
        let child = terminal
            .slave
            .spawn_command(command)
            .expect("application starts");
        drop(terminal.slave);
        let reader = terminal.master.try_clone_reader().expect("terminal reader");
        let mut writer = terminal.master.take_writer().expect("terminal writer");
        let (ready, ready_receiver) = std::sync::mpsc::channel();
        let (input, input_receiver) = std::sync::mpsc::channel::<Vec<u8>>();
        std::thread::spawn(move || {
            if ready_receiver.recv().is_ok() {
                while let Ok(bytes) = input_receiver.recv() {
                    if writer
                        .write_all(&bytes)
                        .and_then(|()| writer.flush())
                        .is_err()
                    {
                        break;
                    }
                }
            }
        });
        let (sender, frames) =
            watch::channel(Buffer::empty(Rect::new(0, 0, self.width, self.height)));
        let (output_sender, output) = watch::channel(Vec::new());
        let width = self.width;
        let height = self.height;
        std::thread::spawn(move || {
            capture_terminal_frames(reader, &sender, &output_sender, ready, width, height);
        });
        TestApplication {
            input: Some(input),
            frames,
            output,
            child,
            clock_listener,
            clock_connection: None,
            home_directory,
        }
    }
}

impl TestApplication {
    pub fn get_home_directory(&self) -> &std::path::Path {
        &self.home_directory
    }

    pub async fn wait_recording(&self, path: &str, expected: &str) {
        timeout(Duration::from_secs(5), async {
            loop {
                match std::fs::read_dir(self.home_directory.join(".shodan/recordings")) {
                    Ok(mut directories) => {
                        if let Some(directory) = directories.next() {
                            let path = directory
                                .expect("the recording directory is readable")
                                .path()
                                .join(path);
                            match std::fs::read(path) {
                                Ok(recording) if recording.starts_with(expected.as_bytes()) => {
                                    return;
                                }
                                Ok(_) => {}
                                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                                Err(error) => panic!("the recording can be read: {error}"),
                            }
                        }
                    }
                    Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                    Err(error) => panic!("the recordings directory can be read: {error}"),
                }
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        })
        .await
        .expect("the recording contains the expected bytes");
    }

    pub async fn advance_time(&mut self, duration: Duration) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};

        timeout(Duration::from_secs(5), async {
            if self.clock_connection.is_none() {
                let listener = self
                    .clock_listener
                    .take()
                    .expect("simulated time is enabled");
                let (connection, _) = listener.accept().await.expect("application clock connects");
                self.clock_connection = Some(connection);
            }
            let connection = self
                .clock_connection
                .as_mut()
                .expect("application clock is connected");
            let nanoseconds =
                u64::try_from(duration.as_nanos()).expect("duration fits in nanoseconds");
            connection
                .write_u64(nanoseconds)
                .await
                .expect("clock advances");
            assert_eq!(
                connection
                    .read_u8()
                    .await
                    .expect("clock acknowledges advance"),
                1
            );
        })
        .await
        .expect("application clock responds");
    }

    pub async fn stop(&mut self) {
        self.send_terminal_input(&[3]);
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        loop {
            if let Some(status) = self
                .child
                .try_wait()
                .expect("application status is available")
            {
                assert!(
                    status.success(),
                    "application exits successfully: {status:?}"
                );
                self.input.take();
                return;
            }
            assert!(
                std::time::Instant::now() < deadline,
                "application exits after Ctrl-C"
            );
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    }

    fn shutdown(&mut self) {
        self.input.take();
        if matches!(self.child.try_wait(), Ok(None)) {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }

    fn send_input(&self, bytes: Vec<u8>) {
        self.input
            .as_ref()
            .expect("the application is running")
            .send(bytes)
            .expect("application receives input");
    }

    pub fn send_terminal_input(&self, bytes: &[u8]) {
        self.send_input(bytes.to_vec());
    }

    pub async fn wait_for_terminal_output(&mut self, expected: &[u8]) {
        timeout(Duration::from_secs(5), async {
            loop {
                if self
                    .output
                    .borrow_and_update()
                    .windows(expected.len())
                    .any(|bytes| bytes == expected)
                {
                    break;
                }
                self.output.changed().await.expect("terminal remains open");
            }
        })
        .await
        .expect("the expected terminal output arrives");
    }

    pub fn press_key(&self, code: KeyCode) {
        let sequence = match code {
            KeyCode::Char('\n') => "\x1b[13;2u".into(),
            KeyCode::Char(c) => c.to_string(),
            KeyCode::Enter => "\r".into(),
            KeyCode::Tab => "\t".into(),
            KeyCode::Esc => "\x1b".into(),
            KeyCode::Backspace => "\x7f".into(),
            KeyCode::Left => "\x1b[D".into(),
            KeyCode::Right => "\x1b[C".into(),
            KeyCode::Up => "\x1b[A".into(),
            KeyCode::Down => "\x1b[B".into(),
            KeyCode::PageUp => "\x1b[5~".into(),
            KeyCode::PageDown => "\x1b[6~".into(),
            KeyCode::End => "\x1b[F".into(),
            _ => panic!("unsupported key {code:?}"),
        };
        self.send_input(sequence.into_bytes());
    }

    pub fn scroll_mouse(&self, kind: MouseEventKind, column: u16, row: u16) {
        let (code, end) = match kind {
            MouseEventKind::Down(MouseButton::Left) => (0, 'M'),
            MouseEventKind::Drag(MouseButton::Left) => (32, 'M'),
            MouseEventKind::Up(MouseButton::Left) => (0, 'm'),
            MouseEventKind::ScrollUp => (64, 'M'),
            MouseEventKind::ScrollDown => (65, 'M'),
            _ => panic!("unsupported mouse {kind:?}"),
        };
        self.send_input(format!("\x1b[<{code};{};{}{end}", column + 1, row + 1).into_bytes());
    }

    pub async fn click_read(&mut self, path: &str) {
        let heading = format!("read {path}");
        let screen = self
            .wait_for_screen(|screen| {
                (2..screen.area.height.saturating_sub(4)).any(|row| {
                    (0..screen.area.width)
                        .map(|column| screen[(column, row)].symbol())
                        .collect::<String>()
                        .starts_with(&heading)
                })
            })
            .await;
        let row = (2..screen.area.height.saturating_sub(4))
            .find(|&row| {
                (0..screen.area.width)
                    .map(|column| screen[(column, row)].symbol())
                    .collect::<String>()
                    .starts_with(&heading)
            })
            .expect("the read request is visible");
        self.scroll_mouse(
            MouseEventKind::Down(crossterm::event::MouseButton::Left),
            0,
            row,
        );
        self.scroll_mouse(
            MouseEventKind::Up(crossterm::event::MouseButton::Left),
            0,
            row,
        );
    }

    pub fn enter_text(&self, text: &str) {
        for character in text.chars() {
            self.press_key(KeyCode::Char(character));
        }
    }

    pub fn send_message(&self, message: &str) {
        self.enter_text(message);
        self.press_key(KeyCode::Enter);
    }

    pub async fn wait_for_next_frame(&mut self) -> Buffer {
        self.frames
            .changed()
            .await
            .expect("the application continues drawing");
        self.frames.borrow_and_update().clone()
    }

    pub async fn wait_for_screen(&mut self, matches: impl Fn(&Buffer) -> bool) -> Buffer {
        let screen_timeout = Duration::from_secs(5);
        timeout(screen_timeout, async {
            let mut screen = self.frames.borrow_and_update().clone();
            loop {
                if matches(&screen) {
                    return screen;
                }
                screen = self.wait_for_next_frame().await;
            }
        })
        .await
        .unwrap_or_else(|_| {
            panic!(
                "the application displays the expected screen; last screen:\n{}",
                read_screen(&self.frames.borrow())
            )
        })
    }
}

impl Drop for TestApplication {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn convert_color(color: vt100::Color) -> Color {
    match color {
        vt100::Color::Default => Color::Reset,
        vt100::Color::Idx(index) => match index {
            0 => Color::Black,
            1 => Color::Red,
            2 => Color::Green,
            3 => Color::Yellow,
            4 => Color::Blue,
            5 => Color::Magenta,
            6 => Color::Cyan,
            7 => Color::Gray,
            8 => Color::DarkGray,
            9 => Color::LightRed,
            10 => Color::LightGreen,
            11 => Color::LightYellow,
            12 => Color::LightBlue,
            13 => Color::LightMagenta,
            14 => Color::LightCyan,
            15 => Color::White,
            _ => Color::Indexed(index),
        },
        vt100::Color::Rgb(r, g, b) => Color::Rgb(r, g, b),
    }
}

pub fn read_screen(buffer: &Buffer) -> String {
    buffer.content().iter().map(Cell::symbol).collect()
}

pub fn is_mcp_status_hidden(buffer: &Buffer) -> bool {
    let status = read_bottom_line(buffer);
    read_screen(buffer).starts_with("╰─ ")
        && !status.contains("MCP ")
        && !status.contains("Tab to reconnect")
}

pub fn read_bottom_line(buffer: &Buffer) -> String {
    let width = usize::from(buffer.area.width);
    let height = usize::from(buffer.area.height);
    let cells = &buffer.content()[(height - 1) * width..];
    let mut line = String::new();
    let mut position = 0;
    while position < cells.len() {
        let symbol = cells[position].symbol();
        line.push_str(symbol);
        position += unicode_width::UnicodeWidthStr::width(symbol).max(1);
    }
    line
}

impl TestApplication {
    pub fn press_shift_enter(&self) {
        self.send_input(b"\x1b[13;2u".to_vec());
    }
    pub fn paste_text(&self, text: &str) {
        self.send_input(format!("\x1b[200~{text}\x1b[201~").into_bytes());
    }
    pub fn press_control_end(&self) {
        self.send_input(b"\x1b[1;5F".to_vec());
    }
    pub fn press_control_key(&self, character: char) {
        self.press_modified_key(character, KeyModifiers::CONTROL);
    }
    pub fn press_modified_key(&self, character: char, modifiers: KeyModifiers) {
        let modifier = if modifiers == KeyModifiers::CONTROL {
            5
        } else if modifiers == KeyModifiers::ALT {
            3
        } else {
            panic!("unsupported modifier")
        };
        self.send_input(format!("\x1b[{};{}u", u32::from(character), modifier).into_bytes());
    }
}

pub fn read_history(buffer: &Buffer) -> String {
    let width = usize::from(buffer.area.width);
    let height = usize::from(buffer.area.height);
    buffer.content()[width.saturating_mul(2)..height.saturating_sub(4) * width]
        .iter()
        .map(Cell::symbol)
        .collect()
}
