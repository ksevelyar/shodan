use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEventKind};

use super::{
    Action, InterfaceInput,
    input::Input,
    screen::{Screen, scroll_down, scroll_up},
};
use crate::sessions::Message;

pub(super) fn handle_input(
    screen: &mut Screen,
    input: InterfaceInput,
    messages: &[Message],
) -> Option<Action> {
    if matches!(input, InterfaceInput::Key(_) | InterfaceInput::Paste(_)) {
        screen.clear_error();
    }
    match input {
        InterfaceInput::Exit => Some(Action::Exit),
        InterfaceInput::Key(key)
            if key.code == KeyCode::Char('c') && key.modifiers.contains(KeyModifiers::CONTROL) =>
        {
            Some(Action::Exit)
        }
        InterfaceInput::Key(key)
            if key.code == KeyCode::Char('r') && key.modifiers == KeyModifiers::CONTROL =>
        {
            screen.toggle_raw_responses();
            None
        }
        InterfaceInput::Key(key) => handle_key(screen, key, messages),
        InterfaceInput::Paste(text) => {
            screen.input.insert(&text);
            None
        }
        InterfaceInput::Mouse(mouse) => {
            match mouse.kind {
                MouseEventKind::ScrollUp => scroll_up(screen, 3),
                MouseEventKind::ScrollDown => scroll_down(screen, 3),
                MouseEventKind::Down(MouseButton::Left) => screen.begin_selection(mouse),
                MouseEventKind::Drag(MouseButton::Left) => screen.extend_selection(mouse),
                MouseEventKind::Up(MouseButton::Left) => screen.finish_selection(mouse),
                _ => {}
            }
            None
        }
        InterfaceInput::Redraw => None,
    }
}

fn handle_key(screen: &mut Screen, key: KeyEvent, messages: &[Message]) -> Option<Action> {
    let width = screen.get_input_width();
    if handle_message_key(&mut screen.input, key, width, messages) {
        return None;
    }
    match key.code {
        KeyCode::Esc => return Some(Action::Abort),
        KeyCode::Tab if key.modifiers.is_empty() => return Some(Action::StartSession),
        KeyCode::Enter => return Some(Action::Submit),
        KeyCode::Char('e') if key.modifiers == KeyModifiers::CONTROL => {
            return Some(Action::EditInput);
        }
        KeyCode::Char('s') if key.modifiers == KeyModifiers::CONTROL => {
            return Some(Action::PrepareHandoff);
        }
        KeyCode::Char(' ') if key.modifiers == KeyModifiers::CONTROL => {
            return Some(Action::SwitchModel);
        }
        KeyCode::Char(character)
            if key.modifiers == KeyModifiers::CONTROL && character.is_ascii_digit() =>
        {
            return Some(Action::SelectModelSlot(i64::from(
                character
                    .to_digit(10)
                    .expect("ASCII digits have a numeric value"),
            )));
        }
        KeyCode::Char(character)
            if key.modifiers == KeyModifiers::CONTROL && character.is_ascii_lowercase() =>
        {
            return Some(Action::SelectPrompt(character));
        }
        KeyCode::End if key.modifiers.contains(KeyModifiers::CONTROL) => {
            screen.scroll_to_bottom();
        }
        KeyCode::PageUp => scroll_up(screen, 8),
        KeyCode::PageDown => scroll_down(screen, 8),
        _ => {}
    }
    None
}

fn handle_message_key(
    input: &mut Input,
    key: KeyEvent,
    width: usize,
    messages: &[Message],
) -> bool {
    match key.code {
        KeyCode::Char('l') if key.modifiers == KeyModifiers::CONTROL => {
            input.replace_text(String::new());
        }
        KeyCode::Char(character)
            if key.modifiers.is_empty() || key.modifiers == KeyModifiers::SHIFT =>
        {
            input.insert(&character.to_string());
        }
        KeyCode::Backspace => input.delete_previous(),
        KeyCode::Left => input.move_left(),
        KeyCode::Right => input.move_right(),
        KeyCode::Up | KeyCode::Down => {
            let history = messages
                .iter()
                .filter_map(|message| {
                    if let Message::User(text) = message {
                        Some(text.as_str())
                    } else {
                        None
                    }
                })
                .collect::<Vec<_>>();
            input.move_vertical(key.code == KeyCode::Up, width, &history);
        }
        KeyCode::Enter if key.modifiers.contains(KeyModifiers::SHIFT) => input.insert("\n"),
        _ => return false,
    }
    true
}
