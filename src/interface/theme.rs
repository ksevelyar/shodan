use std::sync::OnceLock;

use ratatui::style::Color;
use syntect::{
    highlighting::{StyleModifier, Theme, ThemeItem, ThemeSettings},
    parsing::SyntaxSet,
};

pub(super) fn get_syntaxes() -> &'static SyntaxSet {
    static SYNTAXES: OnceLock<SyntaxSet> = OnceLock::new();
    SYNTAXES.get_or_init(two_face::syntax::extra_newlines)
}

pub(super) enum Palette {
    DarkPurple,
    DarkGrayPurple,
    WarmWhite,
    PaleBlue,
    MutedBlueGray,
    DeepBlueGray,
    MutedGray,
    Yellow,
    Teal,
    Red,
    DarkRed,
    MutedGreen,
    DarkGreen,
    MutedMagenta,
    Lavender,
}

impl From<Palette> for Color {
    fn from(color: Palette) -> Self {
        match color {
            Palette::DarkPurple => Self::Rgb(27, 22, 31),
            Palette::DarkGrayPurple => Self::Rgb(38, 34, 41),
            Palette::WarmWhite => Self::Rgb(200, 195, 185),
            Palette::PaleBlue => Self::Rgb(200, 214, 243),
            Palette::MutedBlueGray => Self::Rgb(145, 159, 186),
            Palette::DeepBlueGray => Self::Rgb(94, 107, 133),
            Palette::MutedGray => Self::Rgb(129, 124, 134),
            Palette::Yellow => Self::Rgb(213, 170, 42),
            Palette::Teal => Self::Rgb(84, 198, 181),
            Palette::Red => Self::Rgb(200, 78, 78),
            Palette::DarkRed => Self::Rgb(73, 30, 39),
            Palette::MutedGreen => Self::Rgb(87, 161, 109),
            Palette::DarkGreen => Self::Rgb(30, 52, 39),
            Palette::MutedMagenta => Self::Rgb(193, 111, 180),
            Palette::Lavender => Self::Rgb(202, 169, 250),
        }
    }
}

fn get_syntax_color(color: Color) -> syntect::highlighting::Color {
    let Color::Rgb(red, green, blue) = color else {
        unreachable!("Joker colors are RGB")
    };
    syntect::highlighting::Color {
        r: red,
        g: green,
        b: blue,
        a: 255,
    }
}

pub(super) fn get_syntax_theme() -> &'static Theme {
    static THEME: OnceLock<Theme> = OnceLock::new();
    THEME.get_or_init(|| {
        let colors = [
            ("comment", Color::from(Palette::DeepBlueGray)),
            (
                "punctuation.definition.deleted.diff",
                Color::from(Palette::Red),
            ),
            (
                "punctuation.definition.inserted.diff",
                Color::from(Palette::MutedGreen),
            ),
            ("entity.name.function", Color::from(Palette::MutedGreen)),
            (
                "keyword, storage, storage.type.function",
                Color::from(Palette::Red),
            ),
            ("string", Color::Rgb(89, 122, 144)),
            (
                "entity.name.type, support.type, storage.type",
                Color::from(Palette::Yellow),
            ),
            (
                "constant.numeric, constant.character, constant.language",
                Color::Rgb(255, 206, 80),
            ),
            ("variable", Color::from(Palette::Teal)),
            (
                "entity.name, support.function",
                Color::from(Palette::MutedMagenta),
            ),
        ];
        let scopes = colors
            .into_iter()
            .map(|(selector, color)| ThemeItem {
                scope: selector.parse().expect("the syntax selector is valid"),
                style: StyleModifier {
                    foreground: Some(get_syntax_color(color)),
                    ..StyleModifier::default()
                },
            })
            .chain(
                [
                    ("markup.deleted.diff", Palette::DarkRed),
                    ("markup.inserted.diff", Palette::DarkGreen),
                ]
                .into_iter()
                .map(|(selector, color)| ThemeItem {
                    scope: selector.parse().expect("the syntax selector is valid"),
                    style: StyleModifier {
                        background: Some(get_syntax_color(Color::from(color))),
                        ..StyleModifier::default()
                    },
                }),
            )
            .collect();
        Theme {
            settings: ThemeSettings {
                foreground: Some(get_syntax_color(Color::from(Palette::PaleBlue))),
                background: Some(get_syntax_color(Color::from(Palette::DarkPurple))),
                ..ThemeSettings::default()
            },
            scopes,
            ..Theme::default()
        }
    })
}
