//! The panel of second keys shown along the bottom while a two-step key waits.

use ratatui::prelude::*;
use ratatui::widgets::{Clear, Widget};

use super::layout::{below, cells, line};
use super::theme;

/// The width of one hint's column.
const COLUMN: u16 = 20;

/// Second keys and what each does.
pub struct HintPanel {
    /// What the first key is for.
    pub title: &'static str,

    /// Each second key and what it does.
    pub hints: Vec<(char, String)>,
}

impl Widget for &HintPanel {
    fn render(self, area: Rect, buf: &mut Buffer) {
        let t = theme();
        let columns = (area.width.saturating_sub(4) / COLUMN).max(1);
        let rows = cells(self.hints.len()).div_ceil(columns);
        let panel = below(area, area.height.saturating_sub(rows + 3));
        Clear.render(panel, buf);
        buf.set_style(panel, t.base(t.header));
        buf.set_style(line(panel, 0), Style::new().bg(t.chip));
        let title = Style::new().fg(t.fg).add_modifier(Modifier::BOLD);
        Line::styled(format!("  {}", self.title), title).render(line(panel, 0), buf);
        let grid = below(panel, 2).inner(Margin::new(2, 0));
        for (index, (key, text)) in (0..).zip(&self.hints) {
            let row = line(grid, index / columns);
            let cell = Rect {
                x: row.x + (index % columns) * COLUMN,
                width: COLUMN.min(row.width),
                ..row
            };
            let hint = vec![
                Span::styled(format!(" {key} "), Style::new().fg(t.accent).bg(t.chip)),
                Span::styled(format!(" {text}"), Style::new().fg(t.fg)),
            ];
            Line::from(hint).render(cell.intersection(panel), buf);
        }
    }
}

#[cfg(test)]
mod tests {
    use insta::assert_snapshot;

    use super::*;
    use crate::ui::test_support::render;

    #[test]
    fn hints_fill_columns_along_the_bottom() {
        let panel = HintPanel {
            title: "Go to",
            hints: vec![
                ('g', "top".into()),
                ('i', "INBOX".into()),
                ('a', "Archive".into()),
            ],
        };

        let screen = render(46, 6, |area, buf| (&panel).render(area, buf));

        assert_snapshot!(screen, @"

        Go to

         g  top              i  INBOX
         a  Archive
        ");
    }
}
