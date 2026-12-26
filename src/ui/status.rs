//! The bottom bar: key hints, or a message that just happened. An error too long for one line takes
//! more, as its cause comes last.

use ratatui::prelude::*;
use ratatui::widgets::{Clear, Paragraph, Widget, Wrap};

use super::layout::cells;
use super::theme;

/// The most lines an error takes.
const MOST_LINES: u16 = 5;

/// The columns before an error's text: its mark and a space.
const MARK_WIDTH: u16 = 4;

/// What the bar shows.
pub enum Status<'a> {
    /// Key hints: each key and what it does.
    Hints(&'a [(String, &'static str)]),

    /// Something that succeeded.
    Info(&'a str),

    /// Something that failed, with its causes.
    Error(&'a str),
}

impl Status<'_> {
    /// How many lines it takes at `width`.
    pub fn height(&self, width: u16) -> u16 {
        match self {
            Status::Error(text) => error_height(text, width),
            Status::Hints(_) | Status::Info(_) => 1,
        }
    }
}

impl Widget for Status<'_> {
    fn render(self, area: Rect, buf: &mut Buffer) {
        let t = theme();
        Clear.render(area, buf);
        buf.set_style(area, t.base(t.bar));
        let line = match self {
            Status::Hints(hints) => hints_line(hints),
            Status::Info(text) => Line::from(vec![
                Span::styled(" ✓ ", Style::new().fg(t.ok)),
                Span::styled(text.to_owned(), Style::new().fg(t.fg)),
            ]),
            Status::Error(text) => {
                error_text(text).render(beside_mark(area), buf);
                Line::from(Span::styled(" ✗ ", Style::new().fg(t.bar).bg(t.error)))
            }
        };
        line.render(area, buf);
    }
}

/// An error's text, wrapped.
fn error_text(text: &str) -> Paragraph<'_> {
    Paragraph::new(text)
        .style(Style::new().fg(theme().error))
        .wrap(Wrap { trim: true })
}

/// `area` without the columns of the mark.
fn beside_mark(area: Rect) -> Rect {
    let taken = MARK_WIDTH.min(area.width);
    Rect {
        x: area.x + taken,
        width: area.width - taken,
        ..area
    }
}

/// The lines `text` wraps to at `width`, found by drawing it aside.
fn error_height(text: &str, width: u16) -> u16 {
    let area = beside_mark(Rect::new(0, 0, width, MOST_LINES));
    let mut aside = Buffer::empty(area);
    error_text(text).render(area, &mut aside);
    let blank = |y: &u16| (area.left()..area.right()).all(|x| aside[(x, *y)].symbol() == " ");
    let blanks = area.rows().map(|row| row.y).rev().take_while(blank).count();
    (MOST_LINES - cells(blanks)).max(1)
}

/// Each key as a chip, then what it does.
fn hints_line(hints: &[(String, &'static str)]) -> Line<'static> {
    let t = theme();
    let hint = |(key, text): &(String, &'static str)| {
        [
            Span::styled(format!(" {key} "), Style::new().fg(t.fg).bg(t.chip)),
            Span::styled(format!(" {text}  "), Style::new().fg(t.dim)),
        ]
    };
    Line::from(
        std::iter::once(Span::raw(" "))
            .chain(hints.iter().flat_map(hint))
            .collect::<Vec<_>>(),
    )
}

#[cfg(test)]
mod tests {
    use insta::assert_snapshot;

    use super::*;
    use crate::ui::test_support::render;

    #[test]
    fn a_long_error_wraps_so_its_cause_shows() {
        let error = Status::Error("list mailboxes: the config /home/rae/c.toml: line 3");

        let height = error.height(30);
        let screen = render(30, height, |area, buf| error.render(area, buf));

        assert_snapshot!(screen, @"
        ✗  list mailboxes: the config
           /home/rae/c.toml: line 3
        ");
    }

    #[test]
    fn hints_info_and_errors_each_read_at_a_glance() {
        let hints = vec![("j/k".to_owned(), "move"), ("?".to_owned(), "help")];
        let draw = |status: Status<'_>| render(40, 1, |area, buf| status.render(area, buf));

        let screens = [
            draw(Status::Hints(&hints)),
            draw(Status::Info("Moved 2 messages")),
            draw(Status::Error("send: no route")),
        ];

        assert_snapshot!(screens.join("\n"), @"
         j/k  move   ?  help
        ✓ Moved 2 messages
        ✗  send: no route
        ");
    }
}
