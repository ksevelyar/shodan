use std::{collections::HashMap, fmt, str::FromStr};

use self::{
    ApplicationAction as App, InterfaceAction as Ui,
    ModifierMatch::{Any, Contains, Exact},
};

use crossterm::event::{KeyCode, KeyModifiers};
use serde::Deserialize;

use crate::application::ApplicationError;

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub(crate) struct Hotkey {
    key: char,
    modifier: Modifier,
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
enum Modifier {
    Alt,
    Ctrl,
}

impl Hotkey {
    fn from_event(key: KeyCode, modifiers: KeyModifiers) -> Option<Self> {
        let KeyCode::Char(key) = key else {
            return None;
        };
        if !(key.is_ascii_lowercase() || key.is_ascii_digit()) {
            return None;
        }
        let modifier = if modifiers == KeyModifiers::ALT {
            Modifier::Alt
        } else if modifiers == KeyModifiers::CONTROL {
            Modifier::Ctrl
        } else {
            return None;
        };
        Some(Self { key, modifier })
    }

    fn get_event(self) -> (KeyCode, KeyModifiers) {
        let modifiers = match self.modifier {
            Modifier::Alt => KeyModifiers::ALT,
            Modifier::Ctrl => KeyModifiers::CONTROL,
        };
        (KeyCode::Char(self.key), modifiers)
    }
}

impl FromStr for Hotkey {
    type Err = &'static str;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        let (modifier, key) = value
            .split_once('+')
            .ok_or("expected alt+key or ctrl+key")?;
        let modifier = match modifier {
            "alt" => Modifier::Alt,
            "ctrl" => Modifier::Ctrl,
            _ => return Err("modifier must be alt or ctrl"),
        };
        let mut characters = key.chars();
        let character = characters.next().ok_or("missing hotkey key")?;
        if characters.next().is_some()
            || !(character.is_ascii_lowercase() || character.is_ascii_digit())
        {
            return Err("key must be one lowercase ASCII letter or digit");
        }
        Ok(Self {
            key: character,
            modifier,
        })
    }
}

impl<'de> Deserialize<'de> for Hotkey {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = String::deserialize(deserializer)
            .map_err(|error| serde::de::Error::custom(format!("invalid hotkey: {error}")))?;
        value
            .parse()
            .map_err(|error| serde::de::Error::custom(format!("invalid hotkey {value:?}: {error}")))
    }
}

impl fmt::Display for Hotkey {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let modifier = match self.modifier {
            Modifier::Alt => "alt",
            Modifier::Ctrl => "ctrl",
        };
        write!(formatter, "{modifier}+{}", self.key)
    }
}

#[derive(Clone, Copy)]
pub(crate) enum InterfaceAction {
    ToggleHelp,
    ClearInput,
    ToggleRawResponses,
    DeletePrevious,
    InsertNewline,
    MoveLeft,
    MoveRight,
    MoveUp,
    MoveDown,
    ScrollUp,
    ScrollDown,
    ScrollToBottom,
}

#[derive(Clone)]
pub(crate) enum ApplicationAction {
    Exit,
    Submit,
    Abort,
    SubmitLogin(String),
    CancelLogin,
    EditInput,
    PrepareHandoff,
    StartSession,
    SwitchModel,
    SelectModel { provider: String, model: String },
    SelectPrompt { name: String },
}

#[derive(Clone)]
pub(crate) enum Command {
    Interface(InterfaceAction),
    Application(ApplicationAction),
}

impl fmt::Display for Command {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Interface(Ui::ToggleHelp) => formatter.write_str("Toggle help"),
            Self::Interface(Ui::ClearInput) => formatter.write_str("Clear input"),
            Self::Interface(Ui::ToggleRawResponses) => {
                formatter.write_str("Toggle between rendered and raw model responses")
            }
            Self::Interface(Ui::DeletePrevious) => {
                formatter.write_str("Delete the previous character")
            }
            Self::Interface(Ui::InsertNewline) => formatter.write_str("Insert a newline"),
            Self::Interface(Ui::MoveLeft) => formatter.write_str("Move the cursor left"),
            Self::Interface(Ui::MoveRight) => formatter.write_str("Move the cursor right"),
            Self::Interface(Ui::MoveUp) => {
                formatter.write_str("Move the cursor up or navigate message history")
            }
            Self::Interface(Ui::MoveDown) => {
                formatter.write_str("Move the cursor down or navigate message history")
            }
            Self::Interface(Ui::ScrollUp) => formatter.write_str("Scroll the conversation up"),
            Self::Interface(Ui::ScrollDown) => formatter.write_str("Scroll the conversation down"),
            Self::Interface(Ui::ScrollToBottom) => {
                formatter.write_str("Scroll to the bottom of the conversation")
            }
            Self::Application(App::Exit) => formatter.write_str("Exit"),
            Self::Application(App::Submit) => formatter.write_str("Send or queue the input"),
            Self::Application(App::Abort) => formatter.write_str("Abort the response"),
            Self::Application(App::SubmitLogin(_)) => formatter.write_str("Submit login redirect"),
            Self::Application(App::CancelLogin) => formatter.write_str("Cancel login"),
            Self::Application(App::EditInput) => formatter.write_str("Edit the input with $EDITOR"),
            Self::Application(App::PrepareHandoff) => {
                formatter.write_str("Insert handoff template")
            }
            Self::Application(App::StartSession) => formatter.write_str("Start a new session"),
            Self::Application(App::SwitchModel) => {
                formatter.write_str("Cycle through configured models")
            }
            Self::Application(App::SelectModel { provider, model }) => {
                write!(formatter, "Switch to the {provider}/{model} model")
            }
            Self::Application(App::SelectPrompt { name }) => {
                write!(formatter, "Switch to the {name}.md system prompt")
            }
        }
    }
}

enum ModifierMatch {
    Exact(KeyModifiers),
    Contains(KeyModifiers),
    Any,
}

struct FixedBinding {
    key: KeyCode,
    modifiers: ModifierMatch,
    command: Command,
}

impl FixedBinding {
    fn matches(&self, key: KeyCode, modifiers: KeyModifiers) -> bool {
        self.key == key
            && match self.modifiers {
                ModifierMatch::Exact(expected) => modifiers == expected,
                ModifierMatch::Contains(expected) => modifiers.contains(expected),
                ModifierMatch::Any => true,
            }
    }
}

const fn bind(key: KeyCode, modifiers: ModifierMatch, command: Command) -> FixedBinding {
    FixedBinding {
        key,
        modifiers,
        command,
    }
}

static FIXED_BINDINGS: [FixedBinding; 19] = [
    bind(
        KeyCode::Char('h'),
        Exact(KeyModifiers::CONTROL),
        Command::Interface(Ui::ToggleHelp),
    ),
    bind(
        KeyCode::Char('c'),
        Contains(KeyModifiers::CONTROL),
        Command::Application(App::Exit),
    ),
    bind(
        KeyCode::Char('r'),
        Exact(KeyModifiers::CONTROL),
        Command::Interface(Ui::ToggleRawResponses),
    ),
    bind(
        KeyCode::Char('l'),
        Exact(KeyModifiers::CONTROL),
        Command::Interface(Ui::ClearInput),
    ),
    bind(
        KeyCode::Enter,
        Contains(KeyModifiers::SHIFT),
        Command::Interface(Ui::InsertNewline),
    ),
    bind(
        KeyCode::Backspace,
        Any,
        Command::Interface(Ui::DeletePrevious),
    ),
    bind(KeyCode::Left, Any, Command::Interface(Ui::MoveLeft)),
    bind(KeyCode::Right, Any, Command::Interface(Ui::MoveRight)),
    bind(KeyCode::Up, Any, Command::Interface(Ui::MoveUp)),
    bind(KeyCode::Down, Any, Command::Interface(Ui::MoveDown)),
    bind(KeyCode::Esc, Any, Command::Application(App::Abort)),
    bind(
        KeyCode::Tab,
        Exact(KeyModifiers::NONE),
        Command::Application(App::StartSession),
    ),
    bind(KeyCode::Enter, Any, Command::Application(App::Submit)),
    bind(
        KeyCode::Char('e'),
        Exact(KeyModifiers::CONTROL),
        Command::Application(App::EditInput),
    ),
    bind(
        KeyCode::Char('s'),
        Exact(KeyModifiers::CONTROL),
        Command::Application(App::PrepareHandoff),
    ),
    bind(
        KeyCode::Char(' '),
        Exact(KeyModifiers::CONTROL),
        Command::Application(App::SwitchModel),
    ),
    bind(
        KeyCode::End,
        Contains(KeyModifiers::CONTROL),
        Command::Interface(Ui::ScrollToBottom),
    ),
    bind(KeyCode::PageUp, Any, Command::Interface(Ui::ScrollUp)),
    bind(KeyCode::PageDown, Any, Command::Interface(Ui::ScrollDown)),
];

pub(crate) const CONFIGURED_HOTKEY_DESCRIPTION: &str = "Select an assigned system prompt or model";

fn format_key(key: KeyCode, modifiers: KeyModifiers) -> String {
    let mut name = String::new();
    if modifiers.contains(KeyModifiers::CONTROL) {
        name.push_str("Ctrl+");
    }
    if modifiers.contains(KeyModifiers::ALT) {
        name.push_str("Alt+");
    }
    if modifiers.contains(KeyModifiers::SHIFT) {
        name.push_str("Shift+");
    }
    match key {
        KeyCode::Backspace => name.push_str("Backspace"),
        KeyCode::Enter => name.push_str("Enter"),
        KeyCode::Esc => name.push_str("Escape"),
        KeyCode::Char(character) if character.is_ascii_alphanumeric() => {
            name.push(character.to_ascii_uppercase());
        }
        _ => name.push_str(&key.to_string()),
    }
    name
}

#[derive(Default)]
pub(crate) struct Hotkeys {
    configured: HashMap<Hotkey, Command>,
}

impl Hotkeys {
    pub(crate) fn get_bindings(&self) -> Vec<(String, &Command)> {
        let fixed = FIXED_BINDINGS.iter().map(|binding| {
            let modifiers = match binding.modifiers {
                Exact(modifiers) | Contains(modifiers) => modifiers,
                Any => KeyModifiers::NONE,
            };
            (format_key(binding.key, modifiers), &binding.command)
        });
        let configured = self.configured.iter().map(|(hotkey, command)| {
            let (key, modifiers) = hotkey.get_event();
            (format_key(key, modifiers), command)
        });
        let mut bindings: Vec<_> = fixed.chain(configured).collect();
        bindings.sort_by(|left, right| left.0.cmp(&right.0));
        bindings
    }

    pub(crate) fn insert(
        &mut self,
        hotkey: Hotkey,
        action: ApplicationAction,
    ) -> Result<(), ApplicationError> {
        let command = Command::Application(action);
        let (key, modifiers) = hotkey.get_event();
        if let Some(binding) = FIXED_BINDINGS
            .iter()
            .find(|binding| binding.matches(key, modifiers))
        {
            return Err(ApplicationError::Configuration(format!(
                "reserved hotkey {hotkey} for {command}: used for {}",
                binding.command
            )));
        }
        if let Some(previous) = self.configured.get(&hotkey) {
            return Err(ApplicationError::Configuration(format!(
                "duplicate hotkey {hotkey}: {previous} and {command}"
            )));
        }
        self.configured.insert(hotkey, command);
        Ok(())
    }

    pub(crate) fn get(&self, key: KeyCode, modifiers: KeyModifiers) -> Option<&Command> {
        FIXED_BINDINGS
            .iter()
            .find(|binding| binding.matches(key, modifiers))
            .map(|binding| &binding.command)
            .or_else(|| {
                Hotkey::from_event(key, modifiers).and_then(|hotkey| self.configured.get(&hotkey))
            })
    }
}
