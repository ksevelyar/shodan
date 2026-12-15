use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEventKind};

use super::{
    InterfaceInput,
    screen::{Screen, View, scroll_down, scroll_up},
};
use crate::{
    sessions::Message,
    settings::{ApplicationAction, Command, Hotkeys, InterfaceAction},
};

pub(super) fn handle_input(
    screen: &mut Screen,
    input: InterfaceInput,
    messages: &[Message],
    hotkeys: &Hotkeys,
) -> Option<ApplicationAction> {
    if matches!(screen.view, View::Help) {
        return handle_help_input(screen, &input, messages, hotkeys);
    }
    if matches!(input, InterfaceInput::Key(_) | InterfaceInput::Paste(_)) {
        screen.clear_error();
    }
    match input {
        InterfaceInput::Exit => Some(ApplicationAction::Exit),
        InterfaceInput::Key(key) => handle_key(screen, key, messages, hotkeys),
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

fn handle_help_input(
    screen: &mut Screen,
    input: &InterfaceInput,
    messages: &[Message],
    hotkeys: &Hotkeys,
) -> Option<ApplicationAction> {
    match input {
        InterfaceInput::Key(key) => match key.code {
            KeyCode::Esc => None,
            KeyCode::PageUp => {
                screen.help_scroll = screen.help_scroll.saturating_sub(8);
                None
            }
            KeyCode::PageDown => {
                screen.help_scroll = screen
                    .help_scroll
                    .saturating_add(8)
                    .min(screen.maximum_help_scroll);
                None
            }
            _ => {
                let command = hotkeys.get(key.code, key.modifiers)?;
                handle_command(screen, command, messages)
            }
        },
        InterfaceInput::Exit => Some(ApplicationAction::Exit),
        _ => None,
    }
}

fn handle_key(
    screen: &mut Screen,
    key: KeyEvent,
    messages: &[Message],
    hotkeys: &Hotkeys,
) -> Option<ApplicationAction> {
    if let Some(command) = hotkeys.get(key.code, key.modifiers) {
        return handle_command(screen, command, messages);
    }

    if let KeyCode::Char(character) = key.code
        && (key.modifiers.is_empty() || key.modifiers == KeyModifiers::SHIFT)
    {
        screen.input.insert(&character.to_string());
    }
    None
}

fn handle_command(
    screen: &mut Screen,
    command: &Command,
    messages: &[Message],
) -> Option<ApplicationAction> {
    if matches!(screen.view, View::Help)
        && !matches!(command, Command::Interface(InterfaceAction::ToggleHelp))
    {
        screen.view = View::Conversation;
    }

    match command {
        Command::Application(action) if matches!(screen.view, View::ProviderLogin) => {
            match action {
                ApplicationAction::Abort => Some(ApplicationAction::CancelLogin),
                ApplicationAction::Submit if screen.login_active && !screen.input.is_empty() => {
                    Some(ApplicationAction::SubmitLogin(screen.input.take()))
                }
                ApplicationAction::Exit
                | ApplicationAction::EditInput
                | ApplicationAction::PrepareHandoff => Some(action.clone()),
                _ => None,
            }
        }
        Command::Application(action) => Some(action.clone()),
        Command::Interface(action) => {
            handle_interface_action(screen, *action, messages);
            None
        }
    }
}

fn handle_interface_action(screen: &mut Screen, action: InterfaceAction, messages: &[Message]) {
    match action {
        InterfaceAction::ToggleHelp => match screen.view {
            View::Conversation => {
                screen.help_scroll = 0;
                screen.view = View::Help;
            }
            View::Help => screen.view = View::Conversation,
            View::ProviderLogin => {}
        },
        InterfaceAction::ClearInput => screen.input.replace_text(String::new()),
        InterfaceAction::ToggleRawResponses => screen.toggle_raw_responses(),
        InterfaceAction::DeletePrevious => screen.input.delete_previous(),
        InterfaceAction::InsertNewline => screen.input.insert("\n"),
        InterfaceAction::MoveLeft => screen.input.move_left(),
        InterfaceAction::MoveRight => screen.input.move_right(),
        InterfaceAction::MoveUp | InterfaceAction::MoveDown => {
            let width = screen.get_input_width();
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
            screen
                .input
                .move_vertical(matches!(action, InterfaceAction::MoveUp), width, &history);
        }
        InterfaceAction::ScrollUp => scroll_up(screen, 8),
        InterfaceAction::ScrollDown => scroll_down(screen, 8),
        InterfaceAction::ScrollToBottom => screen.scroll_to_bottom(),
    }
}
