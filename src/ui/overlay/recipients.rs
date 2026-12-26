//! A field for addresses, offering people already known as a name is typed.

use ratatui::crossterm::event::{KeyCode, KeyEvent};
use ratatui::prelude::*;
use ratatui::widgets::{Paragraph, Widget, Wrap};

use super::{Edit, Outcome, draw_panel, panel_area};
use crate::mail::{Address, split_addresses};
use crate::ui::layout::{Emphasis, PaneFocus, below, line};
use crate::ui::movement::Movement;
use crate::ui::theme;

/// The panel's size: two rows of addresses, eight people, and a hint.
const SIZE: (u16, u16) = (64, 16);

/// Rows for the addresses and what is being typed.
const FIELD_ROWS: u16 = 2;

/// The addresses of one header, being typed.
pub struct Recipients {
    /// The panel's title.
    title: String,

    /// The addresses entered so far.
    entered: Vec<String>,

    /// What is being typed.
    typed: String,

    /// The people it could mean, likeliest first.
    offered: Vec<Address>,

    /// The person moved to with the arrows, if any.
    chosen: Option<usize>,
}

impl Recipients {
    /// A field titled `title`, holding `entered`.
    pub fn new(title: impl Into<String>, entered: Vec<String>) -> Self {
        Self {
            title: title.into(),
            entered,
            typed: String::new(),
            offered: Vec::new(),
            chosen: None,
        }
    }

    /// What is being typed, to look people up by.
    pub fn typed(&self) -> &str {
        self.typed.trim()
    }

    /// Offers `people` for what is being typed.
    pub fn offer(&mut self, people: Vec<Address>) {
        self.offered = people;
        self.chosen = None;
    }

    /// Applies a key: Tab enters an address and goes on, Enter enters it and answers them all.
    pub fn handle(&mut self, key: KeyEvent) -> Outcome<Vec<String>> {
        if key.code == KeyCode::Tab {
            self.enter();
            return Outcome::Open;
        }
        match Edit::of(key) {
            Some(Edit::Cancel) => return Outcome::Cancelled,
            Some(Edit::Submit) => {
                self.enter();
                return Outcome::Done(std::mem::take(&mut self.entered));
            }
            Some(Edit::Next) => self.step(Movement::Down),
            Some(Edit::Previous) => self.step(Movement::Up),
            Some(Edit::Erase) if self.typed.is_empty() => {
                self.entered.pop();
            }
            Some(edit) => {
                edit.apply(&mut self.typed);
            }
            None => {}
        }
        Outcome::Open
    }

    /// Moves the highlight.
    fn step(&mut self, movement: Movement) {
        let next = |from| movement.index(from, self.offered.len());
        let to = self.highlighted().map_or(0, next);
        self.chosen = (!self.offered.is_empty()).then_some(to);
    }

    /// The person entering would take: the one moved to, else the first while a name is typed. An
    /// address typed out is taken as it is.
    fn highlighted(&self) -> Option<usize> {
        let first = !self.offered.is_empty() && !self.typed.contains('@');
        self.chosen.or(first.then_some(0))
    }

    /// Enters the highlighted person, else what was typed.
    fn enter(&mut self) {
        if self.typed().is_empty() {
            return;
        }
        match self.highlighted().and_then(|at| self.offered.get(at)) {
            Some(person) => self.entered.push(person.written()),
            None => self.entered.extend(split_addresses(&self.typed)),
        }
        self.typed.clear();
        self.offer(Vec::new());
    }
}

impl Widget for &Recipients {
    fn render(self, area: Rect, buf: &mut Buffer) {
        let inner = draw_panel(panel_area(area, SIZE.0, SIZE.1), &self.title, buf);
        self.render_field(inner, buf);
        let people = below(inner, FIELD_ROWS + 1);
        let shown = self.offered.iter().enumerate();
        for (row, (index, person)) in (0..people.height.saturating_sub(2)).zip(shown) {
            let highlighted = self.highlighted() == Some(index);
            let highlight = highlighted.then_some(PaneFocus::Focused);
            render_person(person, highlight, line(people, row), buf);
        }
        let hint = "tab adds another · enter is done";
        let foot = line(inner, inner.height.saturating_sub(1));
        Line::styled(hint, Style::new().fg(theme().faint)).render(foot, buf);
    }
}

impl Recipients {
    /// The addresses entered, then what is being typed.
    fn render_field(&self, inner: Rect, buf: &mut Buffer) {
        let t = theme();
        let field = Rect {
            height: FIELD_ROWS.min(inner.height),
            ..inner
        };
        let entered = self.entered.iter().flat_map(|address| {
            let chip = Style::new().fg(t.fg).bg(t.chip);
            [Span::styled(address.clone(), chip), Span::raw(" ")]
        });
        let typing = [
            Span::styled(self.typed.clone(), Style::new().fg(t.fg)),
            Span::styled("▏", Style::new().fg(t.accent)),
        ];
        Paragraph::new(Line::from_iter(entered.chain(typing)))
            .wrap(Wrap { trim: false })
            .render(field, buf);
    }
}

/// One person, filled when highlighted.
fn render_person(person: &Address, highlight: Option<PaneFocus>, area: Rect, buf: &mut Buffer) {
    let t = theme();
    let (edge, emphasis) = match highlight {
        Some(focus) => ("▌ ", Emphasis::of_row(0, 0, focus)),
        None => ("  ", Emphasis::Plain),
    };
    buf.set_style(area, Style::new().bg(emphasis.background(t.header)));
    let email = person.name.as_ref().map(|_| format!("  {}", person.email));
    let words = vec![
        Span::styled(edge, Style::new().fg(t.accent)),
        Span::styled(person.display_name().to_owned(), Style::new().fg(t.fg)),
        Span::styled(email.unwrap_or_default(), Style::new().fg(t.dim)),
    ];
    Line::from(words).render(area, buf);
}

#[cfg(test)]
mod tests {
    use insta::assert_snapshot;
    use rstest::rstest;

    use super::*;
    use crate::ui::test_support::render;

    /// A field with `typed` in it, offering Ada and Alan.
    fn typing(typed: &str) -> Recipients {
        let mut field = Recipients::new("To", vec!["rae@x.test".into()]);
        for c in typed.chars() {
            field.handle(KeyEvent::from(KeyCode::Char(c)));
        }
        let person = |name: &str, email: &str| Address {
            name: Some(name.into()),
            email: email.into(),
        };
        field.offer(vec![
            person("Ada Lovelace", "ada@x.test"),
            person("Turing, Alan", "alan@x.test"),
        ]);
        field
    }

    #[rstest]
    #[case::the_first_offered("a", &[], "Ada Lovelace <ada@x.test>")]
    #[case::the_one_moved_to("a", &[KeyCode::Down], "\"Turing, Alan\" <alan@x.test>")]
    #[case::an_address_as_typed("a@x.co", &[], "a@x.co")]
    #[case::an_address_completed_with_arrows("a@x", &[KeyCode::Down], "Ada Lovelace <ada@x.test>")]
    fn enter_takes(#[case] typed: &str, #[case] moves: &[KeyCode], #[case] taken: &str) {
        let mut field = typing(typed);
        for &key in moves {
            field.handle(KeyEvent::from(key));
        }

        let answer = field.handle(KeyEvent::from(KeyCode::Enter));

        assert!(matches!(answer, Outcome::Done(all) if all == ["rae@x.test", taken]));
    }

    #[test]
    fn backspace_on_nothing_typed_takes_the_last_address_away() {
        let mut field = Recipients::new("To", vec!["a@x.test".into(), "b@x.test".into()]);

        field.handle(KeyEvent::from(KeyCode::Backspace));

        assert_eq!(field.entered, ["a@x.test"]);
    }

    #[test]
    fn people_are_listed_under_what_is_typed() {
        let field = typing("a");

        let screen = render(60, 12, |area, buf| (&field).render(area, buf));

        assert_snapshot!(screen, @"
        To

        rae@x.test a▏


        ▌ Ada Lovelace  ada@x.test
          Turing, Alan  alan@x.test

        tab adds another · enter is done
        ");
    }
}
