//! What is coming up, over every calendar: a floating panel with a band for each day.

use itertools::Itertools as _;
use jiff::Timestamp;
use jiff::civil::Date;
use ratatui::crossterm::event::{KeyCode, KeyEvent};
use ratatui::layout::Flex;
use ratatui::prelude::*;
use ratatui::widgets::{Clear, Widget};

use super::layout::{Emphasis, PaneFocus, Placeholder, below, line};
use super::movement::Movement;
use super::overlay::Outcome;
use super::{dates, theme};
use crate::calendar::{Agenda, Calendar, Event, Plan};
use crate::mail::When;

/// The widest the panel is.
const WIDTH: u16 = 92;

/// The columns for an event's hours.
const HOURS: usize = 15;

/// The columns for a calendar's name.
const CALENDAR: usize = 14;

/// The keys shown at the foot of the panel.
const KEYS: &str = "enter change   n new   d delete   esc close";

/// The panel.
pub struct AgendaPanel {
    /// The calendars.
    calendars: Vec<Calendar>,

    /// What is coming up, the soonest first.
    events: Vec<Event>,

    /// The day today.
    today: Date,

    /// The highlighted event.
    selected: usize,

    /// Why this may be out of date, or that it is being listed.
    pub standing: Option<String>,
}

/// What to do with an event.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Chosen {
    /// Make a new one on this day.
    New(Date),

    /// Change this one.
    Change(Box<Event>),

    /// Delete this one.
    Delete(Box<Event>),
}

impl AgendaPanel {
    /// What `agenda` holds that isn't over at `now`.
    pub fn new(agenda: &Agenda, now: Timestamp) -> Self {
        let mut panel = Self {
            calendars: Vec::new(),
            events: Vec::new(),
            today: dates::local(now).date(),
            selected: 0,
            standing: None,
        };
        panel.show(agenda, now);
        panel
    }

    /// Shows `agenda` instead, with the same event highlighted if it is still there.
    pub fn show(&mut self, agenda: &Agenda, now: Timestamp) {
        let before = self.events.get(self.selected).cloned();
        self.calendars.clone_from(&agenda.calendars);
        let events = agenda.events.iter().filter(|event| event.ends() > now);
        self.events = events.cloned().collect();
        let same = |event: &Event| {
            let before = before.as_ref();
            before.is_some_and(|before| event.id == before.id && event.when == before.when)
        };
        let last = self.events.len().saturating_sub(1);
        let found = self.events.iter().position(same);
        self.selected = found.unwrap_or(self.selected.min(last));
    }

    /// Highlights the event that is as `plan` says, if it is listed.
    pub fn highlight(&mut self, plan: &Plan) {
        let mut events = self.events.iter();
        if let Some(index) = events.position(|event| event.plan() == *plan) {
            self.selected = index;
        }
    }

    /// A key: moving, choosing something to do, or closing.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "the panel reads a handful of keys and ignores the rest"
    )]
    pub fn handle(&mut self, key: KeyEvent) -> Outcome<Chosen> {
        let movement = match key.code {
            KeyCode::Esc | KeyCode::Char('q') => return Outcome::Cancelled,
            KeyCode::Char('n') => return Outcome::Done(Chosen::New(self.day())),
            KeyCode::Enter | KeyCode::Char('e') => return self.choose(Chosen::Change),
            KeyCode::Char('d') => return self.choose(Chosen::Delete),
            KeyCode::Down | KeyCode::Char('j') => Movement::Down,
            KeyCode::Up | KeyCode::Char('k') => Movement::Up,
            KeyCode::PageDown | KeyCode::Char(' ') => Movement::PageDown,
            KeyCode::PageUp => Movement::PageUp,
            KeyCode::Home | KeyCode::Char('g') => Movement::Top,
            KeyCode::End | KeyCode::Char('G') => Movement::Bottom,
            _ => return Outcome::Open,
        };
        self.selected = movement.index(self.selected, self.events.len());
        Outcome::Open
    }

    /// Does `what` with the highlighted event, if there is one.
    fn choose(&self, what: impl FnOnce(Box<Event>) -> Chosen) -> Outcome<Chosen> {
        let event = self.events.get(self.selected);
        event.map_or(Outcome::Open, |event| {
            Outcome::Done(what(Box::new(event.clone())))
        })
    }

    /// The day of the highlighted event, today without one.
    fn day(&self) -> Date {
        let event = self.events.get(self.selected);
        event.map_or(self.today, |event| self.shown_on(event))
    }

    /// The day `event` is listed under: the one it starts, or today when it has started already.
    fn shown_on(&self, event: &Event) -> Date {
        dates::local(event.starts()).date().max(self.today)
    }

    /// The name of the calendar `event` is in.
    fn calendar(&self, event: &Event) -> &str {
        let mut calendars = self.calendars.iter();
        let calendar = calendars.find(|calendar| calendar.id == event.calendar);
        calendar.map_or("", |calendar| calendar.name.as_str())
    }

    /// The day bands and events as rows, each with the event it shows.
    fn rows(&self, width: usize) -> Vec<(Option<usize>, Line<'static>)> {
        let mut rows = Vec::new();
        let days = self.events.iter().enumerate();
        let days = days.chunk_by(|(_, event)| self.shown_on(event));
        for (day, events) in &days {
            rows.push((None, self.band(day)));
            for (index, event) in events {
                rows.push((Some(index), self.row(event, width)));
            }
        }
        rows
    }

    /// The band above the events of `day`.
    fn band(&self, day: Date) -> Line<'static> {
        let near = match (day - self.today).get_days() {
            0 => "Today · ",
            1 => "Tomorrow · ",
            _ => "",
        };
        let name = format!("  {near}{}", day.strftime("%A, %-d %B"));
        Line::styled(name, Style::new().fg(theme().accent))
    }

    /// One event: its hours, title and place, then its calendar at the right.
    fn row(&self, event: &Event, width: usize) -> Line<'static> {
        let t = theme();
        let place = event.place.as_ref();
        let place = place.map_or_else(String::new, |place| format!("  {place}"));
        let repeats = if event.repeats { "  ↻" } else { "" };
        let invited = match event.guests {
            0 => String::new(),
            count => format!("  {}", guests(count)),
        };
        let room = width.saturating_sub(HOURS + CALENDAR + 4);
        let title = cut(&event.title, room);
        let about = cut(
            &format!("{place}{repeats}{invited}"),
            room - title.chars().count(),
        );
        let gap = room - title.chars().count() - about.chars().count();
        let calendar = cut(self.calendar(event), CALENDAR);
        Line::from(vec![
            Span::styled(format!("{:<HOURS$}", hours(event)), Style::new().fg(t.dim)),
            Span::styled(title, Style::new().fg(t.fg)),
            Span::styled(about, Style::new().fg(t.dim)),
            Span::styled(
                format!("{:gap$}{calendar:>CALENDAR$}", ""),
                Style::new().fg(t.dim),
            ),
        ])
    }
}

/// How many people are invited, in words.
pub fn guests(count: usize) -> String {
    match count {
        1 => "1 guest".to_owned(),
        count => format!("{count} guests"),
    }
}

/// `text` in at most `width` characters, the last a mark when some are left out.
fn cut(text: &str, width: usize) -> String {
    if text.chars().count() <= width {
        return text.to_owned();
    }
    let kept: String = text.chars().take(width.saturating_sub(1)).collect();
    format!("{kept}{}", if width == 0 { "" } else { "…" })
}

/// The hours of `event`, on the day it starts.
fn hours(event: &Event) -> String {
    match event.when {
        When::Days(first, last) if first == last => "all day".to_owned(),
        When::Days(_, last) => format!("until {}", last.strftime("%-d %b")),
        When::Hours(start, end) => {
            let time = |moment| dates::local(moment).strftime("%H:%M").to_string();
            format!("{} – {}", time(start), time(end))
        }
    }
}

impl Widget for &AgendaPanel {
    fn render(self, area: Rect, buf: &mut Buffer) {
        let t = theme();
        let [panel] = Layout::horizontal([Constraint::Max(WIDTH)])
            .flex(Flex::Center)
            .areas(area.inner(Margin::new(2, 1)));
        Clear.render(panel, buf);
        buf.set_style(panel, t.base(t.header));
        let title = line(panel, 0);
        buf.set_style(title, Style::new().bg(t.chip));
        let bold = Style::new().fg(t.fg).add_modifier(Modifier::BOLD);
        Line::styled("  Coming up", bold).render(title, buf);
        if let Some(standing) = &self.standing {
            let standing = Line::styled(format!("{standing}  "), Style::new().fg(t.fg));
            standing.right_aligned().render(title, buf);
        }
        let foot = line(panel, panel.height.saturating_sub(1));
        Line::styled(format!("  {KEYS}"), Style::new().fg(t.dim)).render(foot, buf);
        let list = below(panel, 2);
        let height = list.height.saturating_sub(2);
        self.render_events(Rect { height, ..list }, buf);
    }
}

impl AgendaPanel {
    /// The events, scrolled so that the highlighted one is in sight with the band above it.
    fn render_events(&self, area: Rect, buf: &mut Buffer) {
        if self.events.is_empty() {
            Placeholder("nothing coming up").render(area, buf);
            return;
        }
        let t = theme();
        let rows = self.rows(area.width.into());
        let at = rows
            .iter()
            .position(|&(event, _)| event == Some(self.selected));
        let height = usize::from(area.height);
        let first = (at.unwrap_or_default() + 1).saturating_sub(height);
        for (offset, (event, row)) in (0..area.height).zip(rows.into_iter().skip(first)) {
            let place = line(area, offset);
            let Some(event) = event else {
                buf.set_style(place, Style::new().bg(t.band));
                row.render(place, buf);
                continue;
            };
            let emphasis = Emphasis::of_row(event, self.selected, PaneFocus::Focused);
            buf.set_style(place, Style::new().bg(emphasis.background(t.header)));
            if emphasis == Emphasis::Focused {
                Line::styled("▌", Style::new().fg(t.accent)).render(place, buf);
            }
            row.render(place.inner(Margin::new(2, 0)), buf);
        }
    }
}

#[cfg(test)]
mod tests {
    use insta::assert_snapshot;
    use jiff::civil::date;
    use jiff::tz::TimeZone;

    use super::*;
    use crate::ui::test_support::render;

    /// The moment the clock here says `hour` on `day` June 2020.
    fn at(day: i8, hour: i8) -> Timestamp {
        let there = date(2020, 6, day).at(hour, 0, 0, 0);
        let there = there.to_zoned_datetime(TimeZone::system());
        there.expect("a time").timestamp()
    }

    /// An event called `title` at `when`.
    fn event(title: &str, when: When) -> Event {
        Event {
            calendar: "home".to_owned(),
            id: title.to_owned(),
            etag: None,
            uid: None,
            title: title.to_owned(),
            when,
            place: None,
            repeats: false,
            guests: 0,
            free: false,
        }
    }

    /// Four events around noon on Monday 15 June, one of them over.
    fn panel() -> AgendaPanel {
        let days = When::Days(date(2020, 6, 14), date(2020, 6, 16));
        let choir = Event {
            place: Some("St Mary's Hall".to_owned()),
            repeats: true,
            ..event("Choir", When::Hours(at(16, 19), at(16, 20)))
        };
        let review = Event {
            guests: 2,
            ..event("Review", When::Hours(at(19, 10), at(19, 11)))
        };
        let agenda = Agenda {
            calendars: vec![Calendar {
                id: "home".to_owned(),
                name: "Home".to_owned(),
            }],
            events: vec![
                event("York", days),
                event("Over", When::Hours(at(15, 9), at(15, 10))),
                choir,
                review,
            ],
            window: None,
        };
        AgendaPanel::new(&agenda, at(15, 12))
    }

    /// What `keys` choose.
    fn press(panel: &mut AgendaPanel, keys: &str) -> Option<Chosen> {
        keys.chars().fold(None, |_, key| {
            match panel.handle(KeyEvent::from(KeyCode::Char(key))) {
                Outcome::Done(chosen) => Some(chosen),
                Outcome::Open | Outcome::Cancelled => None,
            }
        })
    }

    #[test]
    fn events_to_come_are_listed_by_day() {
        let screen = render(66, 15, |area, buf| (&panel()).render(area, buf));

        assert_snapshot!(screen, @"

          Coming up

          Today · Monday, 15 June
        ▌ until 16 Jun   York                                   Home
          Tomorrow · Tuesday, 16 June
          19:00 – 20:00  Choir  St Mary's Hall  ↻               Home
          Friday, 19 June
          10:00 – 11:00  Review  2 guests                       Home




          enter change   n new   d delete   esc close
        ");
    }

    #[test]
    fn a_new_event_starts_on_the_highlighted_day() {
        let chosen = press(&mut panel(), "jjn");

        assert_eq!(chosen, Some(Chosen::New(date(2020, 6, 19))));
    }

    #[test]
    fn the_highlighted_event_stays_so_when_others_go() {
        let mut panel = panel();
        press(&mut panel, "jj");
        let agenda = Agenda {
            events: panel.events[1..].to_vec(),
            ..Agenda::default()
        };

        panel.show(&agenda, at(15, 12));

        let chosen = press(&mut panel, "d");
        let Some(Chosen::Delete(event)) = chosen else {
            panic!("{chosen:?}");
        };
        assert_eq!(event.title, "Review");
    }
}
