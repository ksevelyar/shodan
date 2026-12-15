use crossterm::event::MouseEvent;
use ratatui::{Frame, layout::Rect, style::Color};
use unicode_width::UnicodeWidthStr;

use super::theme::Palette;

pub(super) struct Viewport {
    pub area: Rect,
    pub conversation_height: u16,
    pub start: usize,
}

#[derive(Clone, Copy, Eq, Ord, PartialEq, PartialOrd)]
enum SelectionRow {
    Top,
    Separator,
    Conversation(usize),
    Panel(u16),
}

#[derive(Clone, Copy, Eq, Ord, PartialEq, PartialOrd)]
struct SelectionPosition {
    row: SelectionRow,
    column: u16,
}

struct SelectedCell {
    symbol: String,
    contains_content: bool,
}

pub(super) struct ScreenSelection {
    anchor: SelectionPosition,
    focus: SelectionPosition,
    dragging: bool,
    pub(super) drag_pointer: Option<MouseEvent>,
    moved: bool,
    selected_content: std::collections::BTreeMap<SelectionPosition, SelectedCell>,
    copy_pending: bool,
}

fn get_selection_position(viewport: &Viewport, mouse: MouseEvent) -> Option<SelectionPosition> {
    let area = viewport.area;
    if area.width == 0 || area.height == 0 {
        return None;
    }
    let row = mouse.row.clamp(area.y, area.bottom() - 1) - area.y;
    let conversation_height = viewport.conversation_height;
    let selection_row = if row == 0 {
        SelectionRow::Top
    } else if row == 1 {
        SelectionRow::Separator
    } else if row <= conversation_height + 1 {
        SelectionRow::Conversation(viewport.start + usize::from(row - 2))
    } else {
        SelectionRow::Panel(row - conversation_height - 2)
    };
    Some(SelectionPosition {
        row: selection_row,
        column: mouse.column.clamp(area.x, area.right() - 1) - area.x,
    })
}

pub(super) fn begin_selection(
    selection: &mut Option<ScreenSelection>,
    viewport: &Viewport,
    mouse: MouseEvent,
) {
    *selection = get_selection_position(viewport, mouse).map(|position| ScreenSelection {
        anchor: position,
        focus: position,
        dragging: true,
        drag_pointer: None,
        moved: false,
        selected_content: std::collections::BTreeMap::new(),
        copy_pending: false,
    });
}

pub(super) fn update_selection(
    selection: &mut Option<ScreenSelection>,
    viewport: &Viewport,
    mouse: MouseEvent,
    dragging: bool,
) {
    let Some(position) = get_selection_position(viewport, mouse) else {
        return;
    };
    let Some(selection) = selection.as_mut().filter(|selection| selection.dragging) else {
        return;
    };
    selection.focus = position;
    selection.moved |= dragging;
    selection.dragging = dragging;
    selection.copy_pending = !dragging && selection.anchor != selection.focus;
    selection.drag_pointer = dragging.then_some(mouse);
    let start = selection.anchor.min(selection.focus);
    let end = selection.anchor.max(selection.focus);
    selection
        .selected_content
        .retain(|position, _| *position >= start && *position <= end);
}

pub(super) fn get_clicked_row(
    selection: &ScreenSelection,
    viewport: &Viewport,
    mouse: MouseEvent,
) -> Option<usize> {
    let position = get_selection_position(viewport, mouse)?;
    if selection.dragging
        && !selection.moved
        && selection.anchor == position
        && let SelectionRow::Conversation(row) = position.row
    {
        return Some(row);
    }
    None
}

pub(super) fn take_selected_text(selection: &mut ScreenSelection) -> Option<String> {
    if !std::mem::take(&mut selection.copy_pending) {
        return None;
    }
    Some(get_selected_text(selection))
}

fn get_selected_text(selection: &ScreenSelection) -> String {
    let mut lines = Vec::new();
    let mut current_row = None;
    let mut line = String::new();
    let mut next_column = 0;
    for (position, cell) in &selection.selected_content {
        if current_row != Some(position.row) {
            if current_row.is_some() {
                lines.push(std::mem::take(&mut line));
            }
            current_row = Some(position.row);
            next_column = 0;
        }
        if !cell.contains_content || position.column < next_column {
            continue;
        }
        line.push_str(&cell.symbol);
        let width = u16::try_from(cell.symbol.width())
            .unwrap_or(u16::MAX)
            .max(1);
        next_column = position.column.saturating_add(width);
    }
    if current_row.is_some() {
        lines.push(line);
    }
    lines.join("\n")
}

pub(super) fn draw_selection(
    frame: &mut Frame<'_>,
    selection: &mut Option<ScreenSelection>,
    viewport_start: usize,
    conversation_height: u16,
) {
    let Some(active_selection) = selection.as_mut() else {
        return;
    };
    if active_selection.anchor == active_selection.focus {
        return;
    }
    let start = active_selection.anchor.min(active_selection.focus);
    let end = active_selection.anchor.max(active_selection.focus);
    let area = frame.area();
    let buffer = frame.buffer_mut();
    let mut positions = Vec::new();
    for row in 0..area.height {
        let selection_row = if row == 0 {
            SelectionRow::Top
        } else if row == 1 {
            SelectionRow::Separator
        } else if row <= conversation_height + 1 {
            SelectionRow::Conversation(viewport_start + usize::from(row - 2))
        } else {
            SelectionRow::Panel(row - conversation_height - 2)
        };
        let last_content_column = (0..area.width).rev().find_map(|column| {
            let symbol = buffer[(area.x + column, area.y + row)].symbol();
            (symbol != " ").then(|| {
                let width = u16::try_from(symbol.width()).unwrap_or(u16::MAX).max(1);
                column.saturating_add(width - 1)
            })
        });
        for column in 0..area.width {
            let position = SelectionPosition {
                row: selection_row,
                column,
            };
            let cell = &buffer[(area.x + column, area.y + row)];
            let character_width = u16::try_from(cell.symbol().width())
                .unwrap_or(u16::MAX)
                .max(1);
            let last_character_cell = SelectionPosition {
                row: selection_row,
                column: column.saturating_add(character_width - 1),
            };
            if last_character_cell < start || position > end {
                continue;
            }
            if active_selection
                .selected_content
                .get(&position)
                .is_some_and(|previous| previous.symbol != cell.symbol())
            {
                *selection = None;
                return;
            }
            let contains_content = last_content_column.is_some_and(|last| column <= last);
            active_selection.selected_content.insert(
                position,
                SelectedCell {
                    symbol: cell.symbol().to_owned(),
                    contains_content,
                },
            );
            if contains_content {
                positions.push((area.x + column, area.y + row));
            }
        }
    }
    for position in positions {
        buffer[position].set_fg(Color::from(Palette::DarkPurple));
        buffer[position].set_bg(Color::from(Palette::Yellow));
    }
}
