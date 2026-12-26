//! A few lines of reply typed under the message they answer, for when an editor is too much.

use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::prelude::*;
use ratatui::widgets::{Clear, Widget};
use ratatui_textarea::{TextArea, WrapMode};

use super::Outcome;
use crate::ui::layout::{below, line};
use crate::ui::theme;

/// The box's height: a title, the text, and a hint.
const HEIGHT: u16 = 11;

/// The reply being typed.
pub struct ReplyBox {
    /// Who it goes to.
    to: String,

    /// The text.
    field: TextArea<'static>,
}

/// What to do with a finished reply.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Finish {
    /// Send it.
    Send,

    /// Go on in the editor.
    Edit,

    /// Look it over before sending, saving or discarding it.
    Review,
}

impl ReplyBox {
    /// An empty reply to `to`.
    pub fn new(to: impl Into<String>) -> Self {
        let mut field = TextArea::default();
        field.set_wrap_mode(WrapMode::WordOrGlyph);
        field.set_cursor_line_style(Style::new());
        Self {
            to: to.into(),
            field,
        }
    }

    /// What has been typed.
    pub fn words(&self) -> String {
        self.field.lines().join("\n").trim().to_owned()
    }

    /// Applies a key: ctrl-s sends, ctrl-o goes on in the editor, Esc closes an empty box and
    /// otherwise shows the reply for review; the rest edits.
    pub fn handle(&mut self, key: KeyEvent) -> Outcome<Finish> {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        if ctrl && key.code == KeyCode::Char('s') {
            return Outcome::Done(Finish::Send);
        }
        if ctrl && key.code == KeyCode::Char('o') {
            return Outcome::Done(Finish::Edit);
        }
        if key.code == KeyCode::Esc {
            return if self.words().is_empty() {
                Outcome::Cancelled
            } else {
                Outcome::Done(Finish::Review)
            };
        }
        self.field.input(key);
        Outcome::Open
    }
}

impl Widget for &ReplyBox {
    fn render(self, area: Rect, buf: &mut Buffer) {
        let t = theme();
        let height = HEIGHT.min(area.height);
        let area = below(area, area.height - height);
        Clear.render(area, buf);
        buf.set_style(area, t.base(t.header));
        let title = line(area, 0);
        buf.set_style(title, Style::new().bg(t.chip));
        let bold = Style::new().fg(t.fg).add_modifier(Modifier::BOLD);
        Line::styled(format!("   Reply to {}", self.to), bold).render(title, buf);
        let inner = below(area, 1).inner(Margin::new(3, 1));
        let [field, foot] =
            Layout::vertical([Constraint::Fill(1), Constraint::Length(1)]).areas(inner);
        self.field.render(field, buf);
        let hint = "ctrl-s send · ctrl-o editor · esc review";
        Line::styled(hint, Style::new().fg(t.dim)).render(foot, buf);
    }
}

#[cfg(test)]
mod tests {
    use insta::assert_snapshot;
    use rstest::rstest;

    use super::*;
    use crate::ui::test_support::render;

    /// A box with `text` typed into it.
    fn typed(text: &str) -> ReplyBox {
        let mut reply = ReplyBox::new("Ada Lovelace");
        for c in text.chars() {
            let code = if c == '\n' {
                KeyCode::Enter
            } else {
                KeyCode::Char(c)
            };
            reply.handle(KeyEvent::from(code));
        }
        reply
    }

    #[rstest]
    #[case::nothing_typed("", None)]
    #[case::only_blank_lines(" \n\n", None)]
    #[case::words("Yes", Some(Finish::Review))]
    fn esc_never_drops_words(#[case] text: &str, #[case] expected: Option<Finish>) {
        let finish = match typed(text).handle(KeyEvent::from(KeyCode::Esc)) {
            Outcome::Done(finish) => Some(finish),
            Outcome::Open | Outcome::Cancelled => None,
        };

        assert_eq!(finish, expected);
    }

    #[test]
    fn long_lines_wrap_and_the_keys_are_shown() {
        let reply = typed("Yes, Friday works for me and for the others too.\nSee you there.");

        let screen = render(44, 14, |area, buf| (&reply).render(area, buf));

        assert_snapshot!(screen);
    }
}
