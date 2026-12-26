//! The conversation at the side of the message it belongs to: a line for each message, and the
//! chosen one in full.

use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::prelude::*;
use ratatui::widgets::{Clear, Paragraph, Widget, Wrap};

use super::conversation::{Turn, own_words, sent, words};
use super::find::rows_of;
use crate::mail::MessageRef;
use crate::ui::layout::{below, line};
use crate::ui::movement::Movement;
use crate::ui::overlay::Outcome;
use crate::ui::theme;

/// Rows a page key scrolls the chosen message.
const PAGE: u16 = 10;

/// Rows kept above the chosen message, so the one before it stays in sight.
const LEAD: u16 = 3;

/// The conversation, and where in it the reader has got.
pub struct Drawer {
    /// Its messages, oldest first.
    turns: Vec<Turn>,

    /// The index of the message in full.
    chosen: usize,

    /// Rows scrolled past the start of the chosen message.
    scroll: u16,
}

impl Drawer {
    /// The conversation `turns`, starting at the message before the one open beside it, as that is
    /// most likely what it answers.
    pub fn new(turns: Vec<Turn>) -> Self {
        let open = turns.iter().position(|turn| turn.selected);
        let chosen = match open {
            Some(0) => 1.min(turns.len().saturating_sub(1)),
            Some(open) => open - 1,
            None => 0,
        };
        Self {
            turns,
            chosen,
            scroll: 0,
        }
    }

    /// Shows `turns` instead, staying at the chosen message while it is among them.
    pub fn show(&mut self, turns: Vec<Turn>) {
        let place = self.turns.get(self.chosen).map(|turn| &turn.place);
        let kept = turns.iter().position(|turn| Some(&turn.place) == place);
        *self = match kept {
            Some(chosen) => Self {
                turns,
                chosen,
                scroll: self.scroll,
            },
            None => Self::new(turns),
        };
    }

    /// Applies a key: `j` and `k` choose a message, space and the page keys scroll it, Enter
    /// answers with it, and Esc or `q` closes the drawer.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "the drawer reads a handful of keys and ignores the rest"
    )]
    pub fn handle(&mut self, key: KeyEvent) -> Outcome<MessageRef> {
        if key.modifiers.contains(KeyModifiers::CONTROL) {
            return Outcome::Open;
        }
        match key.code {
            KeyCode::Esc | KeyCode::Char('q') => return Outcome::Cancelled,
            KeyCode::Enter => return self.answer(),
            KeyCode::Char('j') | KeyCode::Down => self.choose(Movement::Down),
            KeyCode::Char('k') | KeyCode::Up => self.choose(Movement::Up),
            KeyCode::Home => self.choose(Movement::Top),
            KeyCode::Char('G') | KeyCode::End => self.choose(Movement::Bottom),
            KeyCode::Char(' ') | KeyCode::PageDown => {
                self.scroll = Movement::PageDown.scroll(self.scroll, PAGE);
            }
            KeyCode::PageUp => self.scroll = Movement::PageUp.scroll(self.scroll, PAGE),
            _ => {}
        }
        Outcome::Open
    }

    /// The chosen message, to open.
    fn answer(&self) -> Outcome<MessageRef> {
        self.turns
            .get(self.chosen)
            .map_or(Outcome::Cancelled, |turn| Outcome::Done(turn.place.clone()))
    }

    /// Moves to another message, from its start.
    fn choose(&mut self, movement: Movement) {
        self.chosen = movement.index(self.chosen, self.turns.len());
        self.scroll = 0;
    }

    /// The conversation as lines, and the line the chosen message starts on.
    fn lines(&self, width: u16) -> (Vec<Line<'static>>, usize) {
        let mut lines = Vec::new();
        let mut start = 0;
        for (index, turn) in self.turns.iter().enumerate() {
            if index == self.chosen {
                start = lines.len();
                lines.push(chosen_title(turn, width));
                lines.extend(words(turn, width));
            } else {
                lines.push(title(turn));
                lines.push(preview(turn, width));
            }
            lines.push(Line::default());
        }
        (lines, start)
    }

    /// The messages, scrolled so the chosen one is in sight.
    fn render_turns(&mut self, area: Rect, buf: &mut Buffer) {
        let (lines, start) = self.lines(area.width);
        let start = rows_of(&lines[..start], area.width).saturating_sub(LEAD);
        let last = rows_of(&lines, area.width).saturating_sub(area.height);
        self.scroll = self.scroll.min(last.saturating_sub(start));
        let top = start.saturating_add(self.scroll).min(last);
        Paragraph::new(lines)
            .wrap(Wrap { trim: false })
            .scroll((top, 0))
            .render(area, buf);
    }
}

impl Widget for &mut Drawer {
    fn render(self, area: Rect, buf: &mut Buffer) {
        let t = theme();
        Clear.render(area, buf);
        buf.set_style(area, t.base(t.header));
        let top = line(area, 0);
        buf.set_style(top, Style::new().bg(t.chip));
        let bold = Style::new().fg(t.fg).add_modifier(Modifier::BOLD);
        let place = format!(
            "  Conversation   {} of {}",
            self.chosen + 1,
            self.turns.len()
        );
        Line::styled(place, bold).render(top, buf);
        let inner = below(area, 1).inner(Margin::new(2, 1));
        let [turns, _, foot] = Layout::vertical([
            Constraint::Fill(1),
            Constraint::Length(1),
            Constraint::Length(1),
        ])
        .areas(inner);
        self.render_turns(turns, buf);
        let hint = "j/k choose · space scroll · enter open · esc close";
        Line::styled(hint, Style::new().fg(t.dim)).render(foot, buf);
    }
}

/// Who wrote a message and when, saying so when it is the one open beside the drawer.
fn title(turn: &Turn) -> Line<'static> {
    let t = theme();
    let bold = Style::new().fg(t.fg).add_modifier(Modifier::BOLD);
    let mut title = Line::from(vec![
        Span::styled(turn.sender.clone(), bold),
        Span::styled(format!("   {}", sent(turn)), Style::new().fg(t.dim)),
    ]);
    if turn.selected {
        title.push_span(Span::styled("   open", Style::new().fg(t.accent)));
    }
    title
}

/// The title of the chosen message, set off across `width`.
fn chosen_title(turn: &Turn, width: u16) -> Line<'static> {
    let t = theme();
    let mut title = title(turn);
    let edge = Span::styled("▌ ", Style::new().fg(t.accent));
    title.spans.insert(0, edge);
    let rest = usize::from(width).saturating_sub(title.width());
    title.push_span(" ".repeat(rest));
    title.style(Style::new().bg(t.selected))
}

/// The first words of a message, on one row.
fn preview(turn: &Turn, width: u16) -> Line<'static> {
    let width = usize::from(width);
    let first = turn.message.as_ref().map_or_else(
        || "Loading…".to_owned(),
        |message| {
            let body = message.body(width);
            let words = own_words(&body).split_whitespace().take(width);
            words.collect::<Vec<_>>().join(" ")
        },
    );
    Line::styled(shortened(&first, width), Style::new().fg(theme().dim))
}

/// `text` cut to `width` cells, ending in `…` when anything was left out.
fn shortened(text: &str, width: usize) -> String {
    if Span::raw(text).width() <= width {
        return text.to_owned();
    }
    let mut short = String::new();
    for c in text.chars() {
        short.push(c);
        if Span::raw(short.as_str()).width() >= width {
            short.pop();
            break;
        }
    }
    format!("{}…", short.trim_end())
}

#[cfg(test)]
mod tests {
    use insta::assert_snapshot;
    use rstest::rstest;

    use super::*;
    use crate::mail::fixtures::message;
    use crate::ui::test_support::render;

    /// A message with `id` saying `text`, open beside the drawer when `open` is its id.
    fn turn(id: &str, text: &str, open: &str) -> Turn {
        Turn {
            sender: format!("Sender {id}"),
            place: MessageRef {
                mailbox: "INBOX".into(),
                id: id.into(),
            },
            message: Some(message(id, "Launch", text)),
            selected: id == open,
        }
    }

    /// Three messages, with `open` beside them.
    fn drawer(open: &str) -> Drawer {
        Drawer::new(vec![
            turn(
                "1",
                "Shall we launch on Friday, or wait for the docs?",
                open,
            ),
            turn("2", "Friday.\n\nThe docs are done.\n> Shall we?", open),
            turn("3", "Then let's ship.", open),
        ])
    }

    /// The id a key answers with.
    fn opened(drawer: &mut Drawer) -> Option<String> {
        match drawer.handle(KeyEvent::from(KeyCode::Enter)) {
            Outcome::Done(place) => Some(place.id),
            Outcome::Open | Outcome::Cancelled => None,
        }
    }

    #[rstest]
    #[case::what_the_last_answers("3", "2")]
    #[case::what_follows_the_first("1", "2")]
    fn it_starts_beside_the_open_message(#[case] open: &str, #[case] chosen: &str) {
        assert_eq!(opened(&mut drawer(open)).as_deref(), Some(chosen));
    }

    #[test]
    fn the_chosen_message_is_in_full_and_the_others_on_one_line() {
        let mut drawer = drawer("3");

        let screen = render(40, 18, |area, buf| (&mut drawer).render(area, buf));

        assert_snapshot!(screen);
    }

    #[test]
    fn the_chosen_message_stays_chosen_when_more_arrive() {
        let mut drawer = drawer("3");

        drawer.show(vec![
            turn("0", "Earlier", "3"),
            turn("1", "One", "3"),
            turn("2", "Two", "3"),
            turn("3", "Three", "3"),
        ]);

        assert_eq!(opened(&mut drawer).as_deref(), Some("2"));
    }

    #[test]
    fn scrolling_past_the_end_stops_there() {
        let long = "word\n\n".repeat(30) + "the end";
        let mut drawer = Drawer::new(vec![turn("1", &long, ""), turn("2", "Next", "2")]);
        let mut screen = String::new();

        for _ in 0..20 {
            drawer.handle(KeyEvent::from(KeyCode::Char(' ')));
            screen = render(40, 12, |area, buf| (&mut drawer).render(area, buf));
        }
        let end = drawer.scroll;
        drawer.handle(KeyEvent::from(KeyCode::PageUp));

        assert!(screen.contains("Next"), "{screen}");
        assert_eq!(drawer.scroll, end - PAGE);
    }
}
