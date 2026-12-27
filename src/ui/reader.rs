//! The message reader: a tinted header card above the body, or the raw source.

mod body;
mod conversation;
mod drawer;
mod event;
mod find;
mod links;
mod page;
mod pictures;
mod source;

use image::DynamicImage;
use itertools::Itertools as _;
use ratatui::prelude::*;
use ratatui::widgets::{Paragraph, Widget, Wrap};

use self::body::{body_lines, reflow};
pub use self::conversation::Turn;
pub use self::drawer::Drawer;
pub use self::event::Fit;
use self::find::Find;
pub use self::pictures::Pictures;
use self::pictures::Spot;
use super::card::{Card, Field, Tone};
use super::layout::{Placeholder, at_most_wide, below};
use super::movement::{Movement, Navigate};
use super::{dates, theme};
use crate::mail::{
    Address, Headers, Invitation, Message, Run, Suggestion, html_lines, suggestions,
};

/// Lines a page key scrolls.
const PAGE: u16 = 15;

/// Lines a nudge scrolls, from the wheel or from another pane.
const NUDGE: usize = 3;

/// The reader's state.
#[derive(Default)]
pub struct Reader {
    /// The message shown, `None` before one is read.
    message: Option<Message>,

    /// The message's links, in the order they are numbered.
    links: Vec<String>,

    /// What the message invites.
    suggestions: Vec<Suggestion>,

    /// The event it is about.
    invitation: Option<Invitation>,

    /// How that event fits in with the calendars, `None` when that isn't known.
    pub fit: Option<Fit>,

    /// The message's HTML laid out, and the width it was laid out for.
    page: Option<(u16, Vec<Vec<Run>>)>,

    /// The images in that HTML.
    pub pictures: Pictures,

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

    /// The widest the body is drawn, `None` for as wide as the pane.
    pub widest: Option<u16>,

    /// The keys its chips show.
    pub keys: ChipKeys,

    /// Every message of the conversation, oldest first, when it is shown whole.
    turns: Vec<Turn>,

    /// Whether the conversation still has to be scrolled to the selected message.
    seek_selected: bool,

    /// How many messages the conversation has, this one included.
    conversation: usize,

    /// What is being looked for in the message.
    find: Option<Find>,
}

/// The keys the header card's chips show.
#[derive(Clone, Debug)]
pub struct ChipKeys {
    /// Answers the invitation, copies the code or opens the page.
    pub suggested: String,

    /// Ends the subscription.
    pub unsubscribe: String,

    /// Shows the whole conversation.
    pub conversation: String,

    /// Loads the images on the web.
    pub images: String,
}

impl Default for ChipKeys {
    fn default() -> Self {
        Self {
            suggested: ".".to_owned(),
            unsubscribe: "U".to_owned(),
            conversation: "E".to_owned(),
            images: ",".to_owned(),
        }
    }
}

/// How wide a message's text may be.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Measure {
    /// As wide as the settings say, for lines that are easy to follow.
    #[default]
    Set,

    /// As wide as the pane.
    Pane,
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

    /// The event the message is about.
    pub fn invitation(&self) -> Option<&Invitation> {
        self.invitation.as_ref()
    }

    /// Clears the reader, ready for the next message.
    pub fn clear(&mut self) {
        *self = Self {
            dense: self.dense,
            widest: self.widest,
            keys: std::mem::take(&mut self.keys),
            pictures: self.pictures.cleared(),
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
        self.links = message.links();
        self.suggestions = suggestions(&message);
        self.invitation = message.invitation();
        self.page = None;
        self.pictures.start(message.images());
        self.message = Some(message);
        self.loading = false;
    }

    /// Takes in images of the message shown, making room for them.
    pub fn show_pictures(&mut self, arrived: Vec<(usize, DynamicImage)>) {
        self.pictures.arrive(arrived);
        self.page = None;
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

    /// Scrolls a few lines at a time, or a page for a page's movement.
    pub fn nudge(&mut self, movement: Movement) {
        let times = match movement {
            Movement::Down | Movement::Up => NUDGE,
            Movement::PageDown | Movement::PageUp | Movement::Top | Movement::Bottom => 1,
        };
        for _ in 0..times {
            self.navigate(movement);
        }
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
        let body = at_most_wide(
            below(area, height + 1).inner(Margin::new(3, 0)),
            self.widest.unwrap_or(u16::MAX),
        );
        if self.turns.is_empty() {
            let (lines, images) = self.own_lines(body.width);
            self.render_body(lines, &images, body, buf);
            return;
        }
        let (lines, start) = conversation::lines(&self.turns, body.width);
        if std::mem::take(&mut self.seek_selected) {
            self.scroll = find::rows_of(&lines[..start], body.width);
        }
        self.render_body(lines, &[], body, buf);
    }

    /// `lines` scrolled, with what was found in them lit and counted below, and room left for
    /// `images`, each with the line it starts on.
    fn render_body(
        &mut self,
        mut lines: Vec<Line<'static>>,
        images: &[(usize, Spot)],
        mut body: Rect,
        buf: &mut Buffer,
    ) {
        if let Some(find) = &mut self.find {
            let said = find.show(&mut lines, body.width, &mut self.scroll);
            let parts = Layout::vertical([Constraint::Fill(1), Constraint::Length(1)]);
            let foot;
            [body, foot] = parts.areas(body);
            Line::styled(said, Style::new().fg(theme().accent)).render(foot, buf);
        }
        let row = |&(line, spot): &(usize, Spot)| (find::rows_of(&lines[..line], body.width), spot);
        let images: Vec<(u16, Spot)> = images.iter().map(row).collect();
        render_scrolled(lines, &mut self.scroll, body, buf);
        for (row, spot) in images {
            let top = i32::from(row) - i32::from(self.scroll);
            self.pictures.place(spot, top, body, buf);
        }
    }

    /// The message's body as lines, and its images with the lines they start on. It is read from
    /// its HTML when it has no words in plain text, or when there are images to see.
    fn own_lines(&mut self, width: u16) -> (Vec<Line<'static>>, Vec<(usize, Spot)>) {
        let Some(message) = &self.message else {
            return (Vec::new(), Vec::new());
        };
        let html = message.html.as_deref();
        let illustrated = html.filter(|_| self.pictures.need_the_page());
        let Some(html) = message.page().or(illustrated) else {
            return (message_lines(message, &self.links, width), Vec::new());
        };
        self.page.take_if(|(before, _)| *before != width);
        let lay_out = || html_lines(html, page::room(width), &self.pictures.showing());
        let (_, page) = self.page.get_or_insert_with(|| (width, lay_out()));
        page::lines(&self.pictures.arrange(page, width), &self.links)
    }

    /// The header card, offering the conversation when there is one, and the images on the web.
    fn message_card(&self, message: &Message) -> Card<'static> {
        let mut card = Card {
            dense: self.dense,
            ..card(message, actions(&self.suggestions, &self.keys))
        };
        let event = self.invitation.as_ref();
        card.fields.extend(event.map_or_default(event::fields));
        card.fields
            .extend(self.fit.as_ref().map_or_default(Fit::fields));
        if self.conversation > 1 {
            let label = if self.turns.is_empty() {
                format!("All {}", self.conversation)
            } else {
                "Only this".to_owned()
            };
            card.actions.push((self.keys.conversation.clone(), label));
        }
        let offered = self.pictures.offered();
        if offered > 0 && self.turns.is_empty() {
            let label = match offered {
                1 => "Load 1 image".to_owned(),
                count => format!("Load {count} images"),
            };
            card.actions.push((self.keys.images.clone(), label));
        }
        card
    }
}

/// The message's plain body as lines, its links numbered.
fn message_lines(message: &Message, links: &[String], width: u16) -> Vec<Line<'static>> {
    let text = message.body(usize::from(width));
    let text = links::mark(&text, links);
    let styled = body_lines(&reflow(&text)).into_iter();
    styled.map(links::styled).collect()
}

/// The message's header card: subject, sender, recipients, date and attachments.
fn card(message: &Message, actions: Vec<(String, String)>) -> Card<'static> {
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
        actions,
    }
}

/// What the message invites, each with its key.
fn actions(suggestions: &[Suggestion], keys: &ChipKeys) -> Vec<(String, String)> {
    let key = |suggestion: &Suggestion| match suggestion {
        Suggestion::Unsubscribe(_) => keys.unsubscribe.clone(),
        Suggestion::Answer | Suggestion::CopyCode(_) | Suggestion::Open { .. } => {
            keys.suggested.clone()
        }
    };
    let mut actions: Vec<(String, String)> = suggestions
        .iter()
        .map(|suggestion| (key(suggestion), suggestion.label()))
        .collect();
    actions.dedup_by(|(next, _), (key, _)| next == key);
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

/// `lines` wrapped into `area`, scrolled by `scroll`. What fits stays put; longer text scrolls
/// until half a screen of it still shows.
fn render_scrolled(lines: Vec<Line<'static>>, scroll: &mut u16, area: Rect, buf: &mut Buffer) {
    let rows = find::rows_of(&lines, area.width);
    let max = if rows <= area.height {
        0
    } else {
        rows - area.height / 2
    };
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
    use rstest::rstest;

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

    #[rstest]
    #[case::lines(&[Movement::Down], "line 4")]
    #[case::lines_back(&[Movement::Down, Movement::Down, Movement::Up], "line 4")]
    #[case::a_page(&[Movement::PageDown], "line 16")]
    fn a_nudge_scrolls_a_few_lines_and_a_page_a_page(
        #[case] movements: &[Movement],
        #[case] first: &str,
    ) {
        let lines: Vec<String> = (1..=60).map(|number| format!("line {number}")).collect();
        let mut reader = reader(&lines.join("\n"));

        for &movement in movements {
            reader.nudge(movement);
        }

        let screen = render(50, 20, |area, buf| reader.render(area, buf));
        let shown = screen.lines().map(str::trim);
        let top = shown.into_iter().find(|line| line.starts_with("line "));
        assert_eq!(top, Some(first));
    }

    #[test]
    fn a_message_that_fits_goes_back_to_its_top() {
        let mut reader = reader("first\n\nlast");
        reader.nudge(Movement::PageDown);

        let screen = render(50, 20, |area, buf| reader.render(area, buf));

        assert!(screen.contains("first"), "{screen}");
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
