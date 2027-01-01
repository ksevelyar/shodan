use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEventKind};

use super::{
    SubmissionStatus, TerminalInput,
    screen::{Screen, View, scroll_down, scroll_up},
};
use crate::{
    agent::Command,
    agent::Message,
    applications::configuration::{
        ApplicationAction, Command as KeyCommand, Hotkeys, InterfaceAction,
    },
};

pub(super) enum InputAction {
    Agent(Command),
    LoginCancel,
    LoginInput(String),
    Edit,
    Handoff,
}

pub(super) fn handle_input(
    screen: &mut Screen,
    input: TerminalInput,
    messages: &[Message],
    hotkeys: &Hotkeys,
    status: SubmissionStatus,
) -> Option<InputAction> {
    if matches!(screen.view, View::Help) {
        return handle_help_input(screen, &input, messages, hotkeys, status);
    }
    if matches!(input, TerminalInput::Key(_) | TerminalInput::Paste(_)) {
        screen.clear_error();
    }
    match input {
        TerminalInput::Exit => Some(InputAction::Agent(Command::Shutdown)),
        TerminalInput::Key(key) => handle_key(screen, key, messages, hotkeys, status),
        TerminalInput::Paste(text) => {
            screen.input.insert(&text);
            None
        }
        TerminalInput::Mouse(mouse) => {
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
        TerminalInput::Redraw => None,
    }
}

fn handle_help_input(
    screen: &mut Screen,
    input: &TerminalInput,
    messages: &[Message],
    hotkeys: &Hotkeys,
    status: SubmissionStatus,
) -> Option<InputAction> {
    match input {
        TerminalInput::Key(key) => match key.code {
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
                handle_command(screen, command, messages, status)
            }
        },
        TerminalInput::Exit => Some(InputAction::Agent(Command::Shutdown)),
        _ => None,
    }
}

fn handle_key(
    screen: &mut Screen,
    key: KeyEvent,
    messages: &[Message],
    hotkeys: &Hotkeys,
    status: SubmissionStatus,
) -> Option<InputAction> {
    if let Some(command) = hotkeys.get(key.code, key.modifiers) {
        return handle_command(screen, command, messages, status);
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
    command: &KeyCommand,
    messages: &[Message],
    status: SubmissionStatus,
) -> Option<InputAction> {
    if matches!(screen.view, View::Help)
        && !matches!(command, KeyCommand::Interface(InterfaceAction::ToggleHelp))
    {
        screen.view = View::Conversation;
    }

    match command {
        KeyCommand::Application(action) => {
            let login = matches!(screen.view, View::ProviderLogin);
            match action {
                ApplicationAction::Abort if login => Some(InputAction::LoginCancel),
                ApplicationAction::Submit
                    if login && screen.login_active && !screen.input.is_empty() =>
                {
                    Some(InputAction::LoginInput(screen.input.take()))
                }
                ApplicationAction::Exit => Some(InputAction::Agent(Command::Shutdown)),
                ApplicationAction::EditInput => Some(InputAction::Edit),
                ApplicationAction::PrepareHandoff => Some(InputAction::Handoff),
                _ if login => None,
                ApplicationAction::Abort => Some(InputAction::Agent(Command::AbortResponse)),
                ApplicationAction::Submit => submit_input(screen, status).map(InputAction::Agent),
                ApplicationAction::StartSession => Some(InputAction::Agent(Command::StartSession)),
                ApplicationAction::SelectModel { provider, model } => {
                    Some(InputAction::Agent(Command::SelectModel {
                        provider: provider.clone(),
                        model: model.clone(),
                    }))
                }
                ApplicationAction::SelectPrompt { name } => {
                    Some(InputAction::Agent(Command::SelectPrompt {
                        name: name.clone(),
                    }))
                }
            }
        }
        KeyCommand::Interface(action) => {
            handle_interface_action(screen, *action, messages);
            None
        }
    }
}

fn submit_input(screen: &mut Screen, status: SubmissionStatus) -> Option<Command> {
    match status {
        SubmissionStatus::Responding => {
            screen.input.queue_message();
            screen.scroll_to_bottom();
            None
        }
        SubmissionStatus::Ready if !screen.input.is_empty() => {
            let message = screen.input.take();
            screen.scroll_to_bottom();
            Some(Command::Submit(vec![Message::Text(message)]))
        }
        SubmissionStatus::Unavailable | SubmissionStatus::Ready => None,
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
                    if let Message::Text(content) = message {
                        Some(content.as_str())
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
        InterfaceAction::ScrollToTop => screen.scroll_to_top(),
        InterfaceAction::ScrollToBottom => screen.scroll_to_bottom(),
    }
}
