use crossterm::event::{Event, KeyCode, KeyEvent, KeyModifiers, MouseEvent, MouseEventKind};
use ratatui::{
    backend::{Backend, ClearType, TestBackend, WindowSize},
    buffer::{Buffer, Cell},
    layout::{Position, Size},
};
use shodan::{application::run, interface::TerminalMode, settings::ApplicationSettings};
use std::{convert::Infallible, io, time::Duration};
use tokio::{
    sync::{mpsc, watch},
    task::JoinHandle,
    time::timeout,
};
use tokio_stream::wrappers::UnboundedReceiverStream;

struct SharedTerminal {
    backend: TestBackend,
    frames: watch::Sender<Buffer>,
}

impl Backend for SharedTerminal {
    type Error = Infallible;

    fn draw<'a, Content>(&mut self, content: Content) -> Result<(), Self::Error>
    where
        Content: Iterator<Item = (u16, u16, &'a Cell)>,
    {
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
        self.backend.clear_region(clear_type)
    }

    fn size(&self) -> Result<Size, Self::Error> {
        self.backend.size()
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
    task: JoinHandle<Result<(), shodan::application::ApplicationError>>,
}

pub fn run_test_application_with_size(
    settings: ApplicationSettings,
    width: u16,
    height: u16,
) -> TestApplication {
    run_test_application_with_server(settings, width, height)
}

pub fn run_test_application_with_server(
    settings: ApplicationSettings,
    width: u16,
    height: u16,
) -> TestApplication {
    let backend = TestBackend::new(width, height);
    let (frames, receiver) = watch::channel(backend.buffer().clone());
    let backend = SharedTerminal { backend, frames };
    let (events, event_receiver) = mpsc::unbounded_channel();
    let task = tokio::spawn(run(settings, || {
        (
            backend,
            UnboundedReceiverStream::new(event_receiver),
            TerminalMode::Unmanaged,
        )
    }));
    TestApplication {
        events,
        frames: receiver,
        task,
    }
}

impl TestApplication {
    pub async fn stop(mut self) {
        self.task.abort();
        let _ = (&mut self.task).await;
    }

    pub fn press_key(&self, code: KeyCode) {
        let key = KeyEvent::new(code, KeyModifiers::NONE);
        self.events
            .send(Ok(Event::Key(key)))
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

pub fn read_bottom_line(buffer: &Buffer) -> String {
    let width = usize::from(buffer.area.width);
    let height = usize::from(buffer.area.height);
    buffer.content()[(height - 1) * width..]
        .iter()
        .map(Cell::symbol)
        .collect()
}

pub fn run_test_application(settings: ApplicationSettings) -> TestApplication {
    run_test_application_with_configured_clipboard(
        settings.with_clipboard_command(vec!["true".to_owned()]),
    )
}

pub fn run_test_application_with_configured_clipboard(
    settings: ApplicationSettings,
) -> TestApplication {
    run_test_application_with_size(settings, 120, 24)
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

    pub fn press_control_end(&self) {
        let key = KeyEvent::new(KeyCode::End, KeyModifiers::CONTROL);
        self.events
            .send(Ok(Event::Key(key)))
            .expect("the application receives terminal input");
    }

    pub fn press_control_key(&self, character: char) {
        let key = KeyEvent::new(KeyCode::Char(character), KeyModifiers::CONTROL);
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
