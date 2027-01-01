use std::collections::BTreeMap;

use crossterm::event::MouseEvent;
use ratatui::{Frame, buffer::Buffer, layout::Rect, style::Color};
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
    pressed_at: (u16, u16),
    dragging: bool,
    pub(super) drag_pointer: Option<MouseEvent>,
    selected_content: BTreeMap<SelectionPosition, SelectedCell>,
    copy_pending: bool,
}

impl Viewport {
    fn get_row(&self, row: u16) -> SelectionRow {
        if row == 0 {
            SelectionRow::Top
        } else if row == 1 {
            SelectionRow::Separator
        } else if row <= self.conversation_height + 1 {
            SelectionRow::Conversation(self.start + usize::from(row - 2))
        } else {
            SelectionRow::Panel(row - self.conversation_height - 2)
        }
    }

    fn get_position(&self, mouse: MouseEvent) -> Option<SelectionPosition> {
        let area = self.area;
        if area.width == 0 || area.height == 0 {
            return None;
        }
        let row = mouse.row.clamp(area.y, area.bottom() - 1) - area.y;
        Some(SelectionPosition {
            row: self.get_row(row),
            column: mouse.column.clamp(area.x, area.right() - 1) - area.x,
        })
    }

    pub(super) fn get_conversation_row(&self, mouse: MouseEvent) -> Option<usize> {
        match self.get_position(mouse)?.row {
            SelectionRow::Conversation(row) => Some(row),
            _ => None,
        }
    }
}

impl ScreenSelection {
    pub(super) fn begin(viewport: &Viewport, mouse: MouseEvent) -> Option<Self> {
        let position = viewport.get_position(mouse)?;
        Some(Self {
            anchor: position,
            focus: position,
            pressed_at: (mouse.column, mouse.row),
            dragging: true,
            drag_pointer: None,
            selected_content: BTreeMap::new(),
            copy_pending: false,
        })
    }

    pub(super) fn drag(&mut self, viewport: &Viewport, mouse: MouseEvent) {
        if !self.dragging {
            return;
        }
        let Some(position) = viewport.get_position(mouse) else {
            return;
        };
        self.drag_pointer = Some(mouse);
        self.set_focus(position);
    }

    pub(super) fn release(&mut self, viewport: &Viewport, mouse: MouseEvent) -> bool {
        if !self.dragging {
            return false;
        }
        let clicked = self.drag_pointer.is_none() && self.pressed_at == (mouse.column, mouse.row);
        self.dragging = false;
        self.drag_pointer = None;
        if !clicked && let Some(position) = viewport.get_position(mouse) {
            self.set_focus(position);
            self.copy_pending = self.anchor != self.focus;
        }
        clicked
    }

    fn set_focus(&mut self, position: SelectionPosition) {
        self.focus = position;
        let start = self.anchor.min(self.focus);
        let end = self.anchor.max(self.focus);
        self.selected_content
            .retain(|position, _| *position >= start && *position <= end);
    }

    pub(super) fn take_selected_text(&mut self) -> Option<String> {
        if !std::mem::take(&mut self.copy_pending) {
            return None;
        }
        let mut lines = Vec::new();
        let mut current_row = None;
        let mut line = String::new();
        let mut next_column = 0;
        for (position, cell) in &self.selected_content {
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
        Some(lines.join("\n"))
    }
}

fn collect_selected_cells(
    selection: &mut ScreenSelection,
    viewport: &Viewport,
    buffer: &Buffer,
) -> Option<Vec<(u16, u16)>> {
    let start = selection.anchor.min(selection.focus);
    let end = selection.anchor.max(selection.focus);
    let area = viewport.area;
    let mut positions = Vec::new();
    for row in 0..area.height {
        let selection_row = viewport.get_row(row);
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
            if selection
                .selected_content
                .get(&position)
                .is_some_and(|previous| previous.symbol != cell.symbol())
            {
                return None;
            }
            let contains_content = last_content_column.is_some_and(|last| column <= last);
            selection.selected_content.insert(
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
    Some(positions)
}

pub(super) fn draw_selection(
    frame: &mut Frame<'_>,
    selection: &mut Option<ScreenSelection>,
    viewport: &Viewport,
) {
    let Some(active_selection) = selection.as_mut() else {
        return;
    };
    if active_selection.anchor == active_selection.focus {
        return;
    }
    let buffer = frame.buffer_mut();
    let Some(positions) = collect_selected_cells(active_selection, viewport, buffer) else {
        *selection = None;
        return;
    };
    for position in positions {
        buffer[position].set_fg(Color::from(Palette::DarkPurple));
        buffer[position].set_bg(Color::from(Palette::Yellow));
    }
}
