use std::io;

use ratatui::{Frame, Terminal, backend::Backend};

#[cfg(unix)]
use crossterm::event::{
    KeyboardEnhancementFlags, PopKeyboardEnhancementFlags, PushKeyboardEnhancementFlags,
};
use crossterm::{
    event::{DisableBracketedPaste, DisableMouseCapture, EnableBracketedPaste, EnableMouseCapture},
    execute,
    terminal::{
        BeginSynchronizedUpdate, EndSynchronizedUpdate, EnterAlternateScreen, LeaveAlternateScreen,
        disable_raw_mode, enable_raw_mode,
    },
};

use super::TerminalMode;
use crate::application::ApplicationError;

pub(super) struct Console<BackendType: Backend> {
    terminal: Terminal<BackendType>,
    session: Option<TerminalSession>,
}

impl<BackendType: Backend> Console<BackendType>
where
    BackendType::Error: Send + Sync + 'static,
{
    pub(super) fn start(
        backend: BackendType,
        mode: TerminalMode,
    ) -> Result<Self, ApplicationError> {
        let session = match mode {
            TerminalMode::Managed => Some(TerminalSession::start().map_err(|error| {
                ApplicationError::Terminal(format!("Failed to initialize terminal: {error}"))
            })?),
            TerminalMode::Unmanaged => None,
        };
        let terminal = Terminal::new(backend).map_err(|error| {
            ApplicationError::Terminal(format!("Failed to initialize terminal: {error}"))
        })?;
        Ok(Self { terminal, session })
    }

    pub(super) fn draw(
        &mut self,
        draw: impl FnOnce(&mut Frame<'_>),
    ) -> Result<(), ApplicationError> {
        synchronize(self.session.is_some(), || {
            self.terminal
                .draw(draw)
                .map(|_| ())
                .map_err(|error| ApplicationError::Terminal(format!("Terminal failed: {error}")))
        })
    }

    pub(super) fn is_managed(&self) -> bool {
        self.session.is_some()
    }

    pub(super) fn restore(&mut self) -> Result<(), ApplicationError> {
        self.session
            .as_mut()
            .map_or(Ok(()), TerminalSession::restore)
            .map_err(|error| {
                ApplicationError::Terminal(format!("Failed to restore terminal: {error}"))
            })
    }

    pub(super) fn resume(&mut self) -> Result<(), ApplicationError> {
        self.session = Some(TerminalSession::start().map_err(|error| {
            ApplicationError::Terminal(format!("Failed to resume terminal: {error}"))
        })?);
        let area = self.terminal.get_frame().area();
        self.terminal.resize(area).map_err(|error| {
            ApplicationError::Terminal(format!("Failed to redraw terminal: {error}"))
        })
    }
}

fn synchronize(
    managed: bool,
    draw: impl FnOnce() -> Result<(), ApplicationError>,
) -> Result<(), ApplicationError> {
    if managed {
        execute!(io::stdout(), BeginSynchronizedUpdate)
            .map_err(|error| ApplicationError::Terminal(format!("Terminal failed: {error}")))?;
    }

    let draw_result = draw();
    let end_result = if managed {
        execute!(io::stdout(), EndSynchronizedUpdate)
            .map_err(|error| ApplicationError::Terminal(format!("Terminal failed: {error}")))
    } else {
        Ok(())
    };

    draw_result?;
    end_result
}

enum BracketedPaste {
    Enabled,
    Disabled,
}

#[cfg(unix)]
enum KeyboardReporting {
    Enabled,
    Disabled,
}

pub(super) struct TerminalSession {
    alternate_screen: bool,
    raw_mode: bool,
    mouse_capture: bool,
    bracketed_paste: BracketedPaste,
    #[cfg(unix)]
    keyboard_reporting: KeyboardReporting,
}

impl TerminalSession {
    pub(super) fn start() -> io::Result<Self> {
        enable_raw_mode()?;
        let mut session = Self {
            alternate_screen: false,
            raw_mode: true,
            mouse_capture: false,
            bracketed_paste: BracketedPaste::Disabled,
            #[cfg(unix)]
            keyboard_reporting: KeyboardReporting::Disabled,
        };
        execute!(io::stdout(), EnterAlternateScreen)?;
        session.alternate_screen = true;
        session.mouse_capture = true;
        execute!(io::stdout(), EnableMouseCapture)?;
        session.bracketed_paste = BracketedPaste::Enabled;
        execute!(io::stdout(), EnableBracketedPaste)?;
        #[cfg(unix)]
        {
            session.keyboard_reporting = KeyboardReporting::Enabled;
            execute!(
                io::stdout(),
                PushKeyboardEnhancementFlags(KeyboardEnhancementFlags::DISAMBIGUATE_ESCAPE_CODES)
            )?;
        }
        Ok(session)
    }

    pub(super) fn restore(&mut self) -> io::Result<()> {
        #[cfg(unix)]
        let keyboard_result = if matches!(self.keyboard_reporting, KeyboardReporting::Enabled) {
            let result = execute!(io::stdout(), PopKeyboardEnhancementFlags);
            if result.is_ok() {
                self.keyboard_reporting = KeyboardReporting::Disabled;
            }
            result
        } else {
            Ok(())
        };
        #[cfg(not(unix))]
        let keyboard_result: io::Result<()> = Ok(());
        let paste_result = if matches!(self.bracketed_paste, BracketedPaste::Enabled) {
            let result = execute!(io::stdout(), DisableBracketedPaste);
            if result.is_ok() {
                self.bracketed_paste = BracketedPaste::Disabled;
            }
            result
        } else {
            Ok(())
        };
        let mouse_result = if self.mouse_capture {
            let result = execute!(io::stdout(), DisableMouseCapture);
            if result.is_ok() {
                self.mouse_capture = false;
            }
            result
        } else {
            Ok(())
        };
        let screen_result = if self.alternate_screen {
            let result = execute!(io::stdout(), LeaveAlternateScreen);
            if result.is_ok() {
                self.alternate_screen = false;
            }
            result
        } else {
            Ok(())
        };
        let raw_result = if self.raw_mode {
            let result = disable_raw_mode();
            if result.is_ok() {
                self.raw_mode = false;
            }
            result
        } else {
            Ok(())
        };
        keyboard_result
            .and(paste_result)
            .and(mouse_result)
            .and(screen_result)
            .and(raw_result)
    }
}

impl Drop for TerminalSession {
    fn drop(&mut self) {
        let _ = self.restore();
    }
}
