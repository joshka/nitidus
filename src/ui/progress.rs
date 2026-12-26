//! How far through a mailbox the user is when taking it one message at a time.

use ratatui::prelude::*;
use ratatui::widgets::Widget;

use super::layout::{cells, line};
use super::theme;

/// Progress through a mailbox.
pub struct Progress {
    /// How many messages there were at the start.
    pub total: usize,

    /// How many are left.
    pub left: usize,

    /// The message after this one, if any.
    pub next: Option<String>,
}

impl Progress {
    /// How many messages have gone.
    fn done(&self) -> usize {
        self.total.saturating_sub(self.left)
    }
}

impl Widget for &Progress {
    fn render(self, area: Rect, buf: &mut Buffer) {
        let t = theme();
        let counts = vec![
            Span::styled(
                format!("{} left", self.left),
                Style::new().fg(t.fg).add_modifier(Modifier::BOLD),
            ),
            Span::styled(format!("  {} done", self.done()), Style::new().fg(t.ok)),
        ];
        Line::from(counts).render(line(area, 1), buf);
        if let Some(next) = &self.next {
            Line::styled(format!("next: {next}"), Style::new().fg(t.faint))
                .render(at_right(line(area, 1), next.chars().count() + 6), buf);
        }
        let bar = line(area, 2);
        let filled = usize::from(bar.width) * self.done() / self.total.max(1);
        let left = usize::from(bar.width) - filled;
        Line::from(vec![
            Span::styled("━".repeat(filled), Style::new().fg(t.ok)),
            Span::styled("━".repeat(left), Style::new().fg(t.chip)),
        ])
        .render(bar, buf);
    }
}

/// The right end of `area`, `width` wide but never over its left third.
fn at_right(area: Rect, width: usize) -> Rect {
    let width = cells(width).min(area.width - area.width / 3);
    Rect {
        x: area.right() - width,
        width,
        ..area
    }
}

#[cfg(test)]
mod tests {
    use insta::assert_snapshot;

    use super::*;
    use crate::ui::test_support::render;

    #[test]
    fn progress_says_what_is_left_and_what_comes_next() {
        let progress = Progress {
            total: 4,
            left: 3,
            next: Some("Ada · Loops".into()),
        };

        let screen = render(40, 4, |area, buf| (&progress).render(area, buf));

        assert_snapshot!(screen, @"

        3 left  1 done         next: Ada · Loops
        ━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━
        ");
    }
}
