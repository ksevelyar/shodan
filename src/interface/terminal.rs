use std::io;

#[cfg(unix)]
use crossterm::event::{
    KeyboardEnhancementFlags, PopKeyboardEnhancementFlags, PushKeyboardEnhancementFlags,
};
use crossterm::{
    event::{DisableBracketedPaste, DisableMouseCapture, EnableBracketedPaste, EnableMouseCapture},
    execute,
    terminal::{EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode},
};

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
