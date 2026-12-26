//! The message reader: a tinted header card above the body, or the raw source.

mod body;
mod conversation;
mod find;
mod links;
mod source;

use itertools::Itertools as _;
use ratatui::prelude::*;
use ratatui::widgets::{Paragraph, Widget, Wrap};

use self::body::{body_lines, reflow};
pub use self::conversation::Turn;
use self::find::Find;
use super::card::{Card, Field, Tone};
use super::layout::{Placeholder, at_most_wide, below};
use super::movement::{Movement, Navigate};
use super::{dates, theme};
use crate::mail::{Address, Headers, Message, Suggestion, suggestions};

/// The widest the body is drawn: mail is mostly hard-wrapped near 72–78 columns.
const MEASURE: u16 = 84;

/// Lines a page key scrolls.
const PAGE: u16 = 15;

/// The reader's state.
#[derive(Default)]
pub struct Reader {
    /// The message shown, `None` before one is read.
    message: Option<Message>,

    /// The message's raw source, once read.
    source: Option<String>,

    /// Which view is shown.
    view: View,

    /// Whether a message is being read.
    pub loading: bool,

    /// The first body line shown.
    scroll: u16,

    /// Whether the header card is squeezed, for a short pane.
    pub dense: bool,

    /// Every message of the conversation, oldest first, when it is shown whole.
    turns: Vec<Turn>,

    /// Whether the conversation still has to be scrolled to the selected message.
    seek_selected: bool,

    /// How many messages the conversation has, this one included.
    conversation: usize,

    /// What is being looked for in the message.
    find: Option<Find>,
}

/// What the reader shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum View {
    /// The decoded message.
    #[default]
    Message,

    /// The raw source.
    Source,
}

impl Reader {
    /// The message shown.
    pub fn message(&self) -> Option<&Message> {
        self.message.as_ref()
    }

    /// Clears the reader, ready for the next message.
    pub fn clear(&mut self) {
        *self = Self {
            dense: self.dense,
            ..Self::default()
        };
    }

    /// Clears the reader and waits for a message.
    pub fn wait(&mut self) {
        self.clear();
        self.loading = true;
    }

    /// Shows a message just read.
    pub fn show(&mut self, message: Message) {
        self.message = Some(message);
        self.loading = false;
    }

    /// Says how many messages the conversation has, and shows `turns` of it when given any.
    pub fn show_conversation(&mut self, size: usize, turns: Vec<Turn>) {
        if self.turns.is_empty() != turns.is_empty() {
            self.scroll = 0;
            self.seek_selected = !turns.is_empty();
        }
        self.conversation = size;
        self.turns = turns;
    }

    /// Looks for `text` in the message, or for its next match when asked again; blank text stops.
    pub fn find(&mut self, text: &str) {
        self.find = (!text.is_empty()).then(|| Find::new(text, self.find.as_ref()));
    }

    /// What is being looked for.
    pub fn finding(&self) -> Option<&str> {
        self.find.as_ref().map(Find::text)
    }

    /// Keeps a source just read, for the source view.
    pub fn set_source(&mut self, source: String) {
        self.source = Some(source);
    }

    /// Switches between the message and its source, answering whether the source still needs
    /// reading.
    pub fn toggle_source(&mut self) -> bool {
        self.view = match self.view {
            View::Message => View::Source,
            View::Source => View::Message,
        };
        self.scroll = 0;
        self.view == View::Source && self.source.is_none()
    }

    /// Whether the source view is shown.
    pub fn showing_source(&self) -> bool {
        self.view == View::Source
    }
}

impl Navigate for Reader {
    fn navigate(&mut self, movement: Movement) -> bool {
        self.scroll = movement.scroll(self.scroll, PAGE);
        false
    }
}

impl Widget for &mut Reader {
    fn render(self, area: Rect, buf: &mut Buffer) {
        let t = theme();
        buf.set_style(area, t.base(t.reader));
        match (self.view, &self.message) {
            (View::Source, _) => {
                source::render(self.source.as_deref(), &mut self.scroll, area, buf);
            }
            (View::Message, Some(_)) => self.render_message(area, buf),
            (View::Message, None) => Placeholder(if self.loading {
                "Loading…"
            } else {
                "Select a message"
            })
            .render(area, buf),
        }
    }
}

impl Reader {
    /// The header card, then the body or conversation below it, then what was found in it.
    fn render_message(&mut self, area: Rect, buf: &mut Buffer) {
        let Some(message) = &self.message else {
            return;
        };
        let card = self.message_card(message);
        let height = card.height().min(area.height);
        card.render(Rect { height, ..area }, buf);
        let body = at_most_wide(below(area, height + 1).inner(Margin::new(3, 0)), MEASURE);
        let (mut lines, start) = if self.turns.is_empty() {
            (message_lines(message, body.width), 0)
        } else {
            conversation::lines(&self.turns, body.width)
        };
        if std::mem::take(&mut self.seek_selected) {
            self.scroll = find::rows_of(&lines[..start], body.width);
        }
        let Some(find) = &mut self.find else {
            render_scrolled(lines, &mut self.scroll, body, buf);
            return;
        };
        let said = find.show(&mut lines, body.width, &mut self.scroll);
        let parts = Layout::vertical([Constraint::Fill(1), Constraint::Length(1)]);
        let [body, foot] = parts.areas(body);
        render_scrolled(lines, &mut self.scroll, body, buf);
        Line::styled(said, Style::new().fg(theme().accent)).render(foot, buf);
    }

    /// The header card, offering the conversation when there is one.
    fn message_card(&self, message: &Message) -> Card<'static> {
        let mut card = Card {
            dense: self.dense,
            ..card(message)
        };
        if self.conversation > 1 {
            let label = if self.turns.is_empty() {
                format!("All {}", self.conversation)
            } else {
                "Only this".to_owned()
            };
            card.actions.push(("E", label));
        }
        card
    }
}

/// The message's body as lines, its links numbered.
fn message_lines(message: &Message, width: u16) -> Vec<Line<'static>> {
    let text = message.body(usize::from(width));
    let text = links::mark(&text, &message.links());
    let lines = body_lines(&reflow(&text)).into_iter();
    lines.map(links::styled).collect()
}

/// The message's header card: subject, sender, recipients, date and attachments.
fn card(message: &Message) -> Card<'static> {
    let headers = &message.headers;
    let subject = headers
        .subject
        .clone()
        .unwrap_or_else(|| "(no subject)".into());
    let title = Line::styled(
        subject,
        Style::new().fg(theme().fg).add_modifier(Modifier::BOLD),
    );
    let chips = message.attachments().map(str::to_owned).collect();
    Card {
        title,
        fields: header_fields(headers),
        chips,
        dense: false,
        actions: actions(message),
    }
}

/// What `.` and `U` do with the message, when its text invites anything.
fn actions(message: &Message) -> Vec<(&'static str, String)> {
    let key = |suggestion: &Suggestion| match suggestion {
        Suggestion::Unsubscribe(_) => "U",
        Suggestion::CopyCode(_) | Suggestion::Open { .. } => ".",
    };
    let mut actions: Vec<(&'static str, String)> = suggestions(message)
        .iter()
        .map(|suggestion| (key(suggestion), suggestion.label()))
        .collect();
    actions.dedup_by_key(|&mut (key, _)| key);
    actions
}

/// The sender and recipients, then the date when the message has one.
fn header_fields(headers: &Headers) -> Vec<Field> {
    let mut fields = vec![
        field("From", &headers.from, Tone::Accent),
        field("To", &headers.to, Tone::Plain),
    ];
    if !headers.cc.is_empty() {
        fields.push(field("Cc", &headers.cc, Tone::Plain));
    }
    if let Some(date) = headers.date.as_deref() {
        fields.push(Field {
            label: "Date",
            value: dates::long(date),
            tone: Tone::Plain,
        });
    }
    fields
}

/// A field listing addresses.
fn field(label: &'static str, addresses: &[Address], tone: Tone) -> Field {
    let value = addresses.iter().join(", ");
    Field { label, value, tone }
}

/// `lines` wrapped into `area`, scrolled by `scroll`, which is kept so half a screen still shows.
fn render_scrolled(lines: Vec<Line<'static>>, scroll: &mut u16, area: Rect, buf: &mut Buffer) {
    let max = find::rows_of(&lines, area.width).saturating_sub(area.height / 2);
    *scroll = (*scroll).min(max);
    Paragraph::new(lines)
        .wrap(Wrap { trim: false })
        .scroll((*scroll, 0))
        .render(area, buf);
}

#[cfg(test)]
mod tests {
    use indoc::indoc;
    use insta::assert_snapshot;

    use super::*;
    use crate::mail::fixtures::message;
    use crate::ui::test_support::render;

    fn reader(text: &str) -> Reader {
        let mut reader = Reader::default();
        reader.show(message("1", "Notes on the loop", text));
        reader
    }

    #[test]
    fn a_message_shows_its_card_over_a_styled_body() {
        let mut reader = reader(indoc! {"
            Hi Rae,

            > Do we need a new card type?

            No.

            -- 
            Ada"});

        let screen = render(50, 16, |area, buf| reader.render(area, buf));

        assert_snapshot!(screen, @"

        Notes on the loop

         From  Ada Lovelace <ada@x.test>
           To  Rae Field <rae@x.test>
                ⎘ notes.pdf


        Hi Rae,

        ┃ Do we need a new card type?

        No.

        --
        Ada
        ");
    }

    #[test]
    fn the_source_view_waits_for_the_source_then_shows_it() {
        let mut reader = reader("body");
        let needs_reading = reader.toggle_source();
        let waiting = render(40, 4, |area, buf| reader.render(area, buf));
        reader.set_source(
            indoc! {"
            From: ada@x.test
            Subject: Notes

            body"}
            .into(),
        );

        let shown = render(40, 8, |area, buf| reader.render(area, buf));

        assert!(needs_reading);
        assert_snapshot!(format!("{waiting}\n---\n{shown}"), @"

           Message source


        ---

           Message source

           From: ada@x.test
           Subject: Notes

           body
        ");
    }

    #[test]
    fn scrolling_keeps_half_the_body_in_view() {
        let long = (1..=40).map(|n| format!("line {n}")).join("\n");
        let mut reader = reader(&long);
        reader.navigate(Movement::Bottom);

        let screen = render(30, 16, |area, buf| reader.render(area, buf));

        assert!(screen.contains("line 40"), "{screen}");
    }

    #[test]
    fn with_nothing_read_it_invites_a_choice() {
        let mut reader = Reader::default();

        let screen = render(30, 6, |area, buf| reader.render(area, buf));

        assert_snapshot!(screen, @"


        Select a message
        ");
    }
}
