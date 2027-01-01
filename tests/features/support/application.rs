use crossterm::event::{Event, KeyCode, KeyEvent, KeyModifiers, MouseEvent, MouseEventKind};
use futures_util::StreamExt;
use ratatui::{
    backend::{Backend, ClearType, TestBackend, WindowSize},
    buffer::{Buffer, Cell},
    layout::{Position, Size},
};
use shdn::applications::{self, CommandLine, tui::TerminalMode};
use std::{
    convert::Infallible,
    io,
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::{
    sync::{mpsc, oneshot, watch},
    task::JoinHandle,
    time::timeout,
};
use tokio_stream::wrappers::UnboundedReceiverStream;

type PendingDraw = (oneshot::Sender<()>, std::sync::mpsc::Receiver<()>);

struct SharedTerminal {
    backend: TestBackend,
    frames: watch::Sender<Buffer>,
    size: watch::Receiver<Size>,
    pending_draw: Arc<Mutex<Option<PendingDraw>>>,
}

impl Backend for SharedTerminal {
    type Error = Infallible;

    fn draw<'a, Content>(&mut self, content: Content) -> Result<(), Self::Error>
    where
        Content: Iterator<Item = (u16, u16, &'a Cell)>,
    {
        let pending = self
            .pending_draw
            .lock()
            .expect("the draw control is available")
            .take();
        if let Some((started, resume)) = pending {
            let _ = started.send(());
            let _ = resume.recv();
        }
        self.backend.draw(content)
    }

    fn hide_cursor(&mut self) -> Result<(), Self::Error> {
        self.backend.hide_cursor()
    }

    fn show_cursor(&mut self) -> Result<(), Self::Error> {
        self.backend.show_cursor()
    }

    fn get_cursor_position(&mut self) -> Result<Position, Self::Error> {
        self.backend.get_cursor_position()
    }

    fn set_cursor_position<Coordinate: Into<Position>>(
        &mut self,
        position: Coordinate,
    ) -> Result<(), Self::Error> {
        self.backend.set_cursor_position(position)
    }

    fn clear(&mut self) -> Result<(), Self::Error> {
        self.backend.clear()
    }

    fn clear_region(&mut self, clear_type: ClearType) -> Result<(), Self::Error> {
        let size = *self.size.borrow();
        if self.backend.size()? != size {
            self.backend.resize(size.width, size.height);
        }
        self.backend.clear_region(clear_type)
    }

    fn size(&self) -> Result<Size, Self::Error> {
        Ok(*self.size.borrow())
    }

    fn window_size(&mut self) -> Result<WindowSize, Self::Error> {
        self.backend.window_size()
    }

    fn flush(&mut self) -> Result<(), Self::Error> {
        let backend = &mut self.backend;
        backend.flush()?;
        self.frames.send_replace(backend.buffer().clone());
        Ok(())
    }
}

pub struct TestApplication {
    pub(super) events: mpsc::UnboundedSender<io::Result<Event>>,
    frames: watch::Receiver<Buffer>,
    task: JoinHandle<Result<(), shdn::agent::ApplicationError>>,
    home_directory: std::path::PathBuf,
    pending_draw: Arc<Mutex<Option<PendingDraw>>>,
}

pub struct PausedDraw {
    started: oneshot::Receiver<()>,
    resume: std::sync::mpsc::Sender<()>,
}

impl PausedDraw {
    pub async fn wait_until_started(&mut self) {
        timeout(Duration::from_secs(5), &mut self.started)
            .await
            .expect("the draw starts in time")
            .expect("the draw starts");
    }

    pub fn resume(self) {
        self.resume.send(()).expect("the draw is waiting");
    }
}

pub struct TestApplicationBuilder {
    home_directory: std::path::PathBuf,
    arguments: Vec<String>,
    clipboard_command: Option<Vec<String>>,
    width: u16,
    height: u16,
}

pub fn build_test_app(home_directory: &std::path::Path) -> TestApplicationBuilder {
    TestApplicationBuilder {
        home_directory: home_directory.to_owned(),
        arguments: Vec::new(),
        clipboard_command: None,
        width: 120,
        height: 24,
    }
}

impl TestApplicationBuilder {
    pub fn with_arguments(mut self, arguments: &[&str]) -> Self {
        self.arguments
            .extend(arguments.iter().map(|argument| (*argument).to_owned()));
        self
    }

    pub fn with_system_prompt(self, name: &str) -> Self {
        self.with_arguments(&["--system-prompt", name])
    }

    pub fn with_prompt(mut self, prompt: &str) -> Self {
        self.arguments
            .extend(["--prompt".to_owned(), prompt.to_owned()]);
        self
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
        let backend = TestBackend::new(self.width, self.height);
        let (frames, receiver) = watch::channel(backend.buffer().clone());
        let (size_sender, size) = watch::channel(Size::new(self.width, self.height));
        let pending_draw = Arc::new(Mutex::new(None));
        let backend = SharedTerminal {
            backend,
            frames,
            size,
            pending_draw: pending_draw.clone(),
        };
        let (events, event_receiver) = mpsc::unbounded_channel();
        let terminal_events = UnboundedReceiverStream::new(event_receiver).inspect(move |event| {
            if let Ok(Event::Resize(width, height)) = event {
                size_sender.send_replace(Size::new(*width, *height));
            }
        });
        let task = tokio::spawn(async move {
            let CommandLine::Run(arguments) = applications::parse_command_line(arguments)? else {
                return Ok(());
            };
            let settings = applications::configuration::load_application_settings(*arguments)?;
            applications::tui::run(settings, || {
                (backend, terminal_events, TerminalMode::Unmanaged)
            })
            .await
        });
        TestApplication {
            events,
            frames: receiver,
            task,
            home_directory,
            pending_draw,
        }
    }
}

impl TestApplication {
    pub fn pause_next_draw(&self) -> PausedDraw {
        let (started, waiting) = oneshot::channel();
        let (resume, resumed) = std::sync::mpsc::channel();
        let mut pending = self
            .pending_draw
            .lock()
            .expect("the draw control is available");
        assert!(pending.is_none(), "only one draw is paused");
        *pending = Some((started, resumed));
        PausedDraw {
            started: waiting,
            resume,
        }
    }

    pub fn get_home_directory(&self) -> &std::path::Path {
        &self.home_directory
    }

    pub async fn wait_recording(&self, expected: &str) {
        let recordings = self.home_directory.join(".shodan/recordings");
        let expected = expected.as_bytes().to_vec();
        tokio::task::spawn_blocking(move || {
            let deadline = std::time::Instant::now() + Duration::from_secs(5);
            loop {
                let mut directories = vec![recordings.clone()];
                let mut response = None;
                while let Some(directory) = directories.pop() {
                    let entries = match std::fs::read_dir(&directory) {
                        Ok(entries) => entries,
                        Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
                        Err(error) => panic!("the recordings directory can be read: {error}"),
                    };
                    for entry in entries {
                        let entry = entry.expect("the recording entry is readable");
                        let path = entry.path();
                        if entry
                            .file_type()
                            .expect("the recording type is readable")
                            .is_dir()
                        {
                            directories.push(path);
                        } else if path
                            .file_name()
                            .is_some_and(|name| name.to_string_lossy().ends_with(".response.txt"))
                        {
                            assert!(
                                response.replace(path).is_none(),
                                "there is only one response recording"
                            );
                        }
                    }
                }
                if let Some(path) = response {
                    match std::fs::read(path) {
                        Ok(bytes) if bytes.starts_with(&expected) => return,
                        Ok(_) => {}
                        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                        Err(error) => panic!("the response recording can be read: {error}"),
                    }
                }
                assert!(
                    std::time::Instant::now() < deadline,
                    "the recording contains the expected bytes"
                );
                std::thread::sleep(Duration::from_millis(5));
            }
        })
        .await
        .expect("the recording wait succeeds");
    }

    pub async fn stop(&mut self) {
        self.press_control_key('c');
        self.wait_for_exit().await;
    }

    pub async fn wait_for_exit(&mut self) {
        timeout(Duration::from_secs(5), &mut self.task)
            .await
            .expect("the application exits")
            .expect("the application task succeeds")
            .expect("the application exits successfully");
    }

    pub fn press_key(&self, code: KeyCode) {
        let key = KeyEvent::new(code, KeyModifiers::NONE);
        self.events
            .send(Ok(Event::Key(key)))
            .expect("the application receives terminal input");
    }

    pub fn resize_terminal(&self, width: u16, height: u16) {
        self.events
            .send(Ok(Event::Resize(width, height)))
            .expect("the application receives terminal input");
    }

    pub fn scroll_mouse(&self, kind: MouseEventKind, column: u16, row: u16) {
        let mouse = MouseEvent {
            kind,
            column,
            row,
            modifiers: KeyModifiers::NONE,
        };
        self.events
            .send(Ok(Event::Mouse(mouse)))
            .expect("the application receives terminal input");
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
        self.task.abort();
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
        let key = KeyEvent::new(KeyCode::Enter, KeyModifiers::SHIFT);
        self.events
            .send(Ok(Event::Key(key)))
            .expect("the application receives terminal input");
    }

    pub fn paste_text(&self, text: &str) {
        self.events
            .send(Ok(Event::Paste(text.to_owned())))
            .expect("the application receives terminal input");
    }

    pub fn press_control_home(&self) {
        let key = KeyEvent::new(KeyCode::Home, KeyModifiers::CONTROL);
        self.events
            .send(Ok(Event::Key(key)))
            .expect("the application receives terminal input");
    }

    pub fn press_control_end(&self) {
        let key = KeyEvent::new(KeyCode::End, KeyModifiers::CONTROL);
        self.events
            .send(Ok(Event::Key(key)))
            .expect("the application receives terminal input");
    }

    pub fn press_control_key(&self, character: char) {
        self.press_modified_key(character, KeyModifiers::CONTROL);
    }

    pub fn press_modified_key(&self, character: char, modifiers: KeyModifiers) {
        let key = KeyEvent::new(KeyCode::Char(character), modifiers);
        self.events
            .send(Ok(Event::Key(key)))
            .expect("the application receives terminal input");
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

pub fn read_login_authorization_url(screen: &Buffer) -> reqwest::Url {
    let history: String = read_history(screen)
        .chars()
        .filter(|character| !character.is_whitespace())
        .collect();
    let authorization_url = history
        .split('│')
        .find(|line| line.starts_with("https://auth.openai.com/"))
        .expect("the authorization URL is displayed");
    reqwest::Url::parse(authorization_url).expect("the authorization URL is valid")
}

pub fn read_login_redirect(screen: &Buffer) -> reqwest::Url {
    let authorization_url = read_login_authorization_url(screen);
    let state = authorization_url
        .query_pairs()
        .find(|(name, _)| name == "state")
        .expect("the authorization URL contains state")
        .1;
    let callback = authorization_url
        .query_pairs()
        .find(|(name, _)| name == "redirect_uri")
        .expect("the authorization URL contains a callback")
        .1;
    let mut redirect = reqwest::Url::parse(&callback).expect("the callback URL is valid");
    redirect.query_pairs_mut().append_pair("state", &state);
    redirect
}
