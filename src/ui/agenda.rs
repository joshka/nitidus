//! What is coming up and what is to be done, over every calendar: a floating panel with a band for
//! each day, and for tasks that are late, for whenever, or done today.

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
use crate::calendar::{Agenda, Calendar, Due, Event, Task, Write};
use crate::mail::When;

/// The widest the panel is.
const WIDTH: u16 = 92;

/// The columns for an event's hours.
const HOURS: usize = 15;

/// The columns for a calendar's name.
const CALENDAR: usize = 14;

/// The mark of what happens more than once.
const REPEATS: &str = "  ↻";

/// The keys shown at the foot of the panel.
const KEYS: &str = "enter change   n new event   t new task   d delete   x task done   esc close";

/// The panel.
pub struct AgendaPanel {
    /// The calendars.
    calendars: Vec<Calendar>,

    /// What is coming up and to be done, in the order shown.
    items: Vec<Item>,

    /// The moment it shows things as of.
    now: Timestamp,

    /// The highlighted item.
    selected: usize,

    /// Why this may be out of date, or that it is being listed.
    pub standing: Option<String>,
}

/// Something in the panel.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Item {
    /// Something that happens.
    Event(Event),

    /// Something to do.
    Task(Task),
}

/// What items are listed under, in the order shown. What can be done today comes before the days
/// to come.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Band {
    /// Tasks that should have been done.
    Overdue,

    /// Today.
    Today,

    /// Tasks for whenever.
    Undated,

    /// Tasks done today.
    Done,

    /// A later day.
    Later(Date),
}

/// What to do with an event or a task.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Chosen {
    /// Make a new one on this day.
    New(Date),

    /// Change this one.
    Change(Box<Event>),

    /// Delete this one.
    Delete(Box<Event>),

    /// Make a new task.
    NewTask,

    /// Change this task.
    ChangeTask(Box<Task>),

    /// Delete this task.
    DeleteTask(Box<Task>),

    /// Mark this task done, or to be done again.
    Tick(Box<Task>),
}

impl Item {
    /// What an event or task that is still there after listing again is known by.
    fn key(&self) -> (&str, Option<Timestamp>, Option<i64>, bool) {
        match self {
            Self::Event(event) => (&event.id, Some(event.starts()), None, false),
            Self::Task(task) => (&task.id, None, task.time, task.done),
        }
    }

    /// The band it is listed under at `now`.
    fn band(&self, now: Timestamp) -> Band {
        let today = dates::local(now).date();
        let on = |moment| match dates::local(moment).date() {
            day if day > today => Band::Later(day),
            _ => Band::Today,
        };
        match self {
            Self::Event(event) => on(event.starts()),
            Self::Task(task) if task.done => Band::Done,
            Self::Task(task) => match task.due {
                None => Band::Undated,
                Some(due) if due.is_over(now) => Band::Overdue,
                Some(due) => on(due.moment()),
            },
        }
    }

    /// The moment it is sorted by within its band.
    fn moment(&self) -> Option<Timestamp> {
        match self {
            Self::Event(event) => Some(event.starts()),
            Self::Task(task) => task.due.map(Due::moment),
        }
    }

    /// The id of the calendar it is in.
    fn calendar(&self) -> &str {
        match self {
            Self::Event(event) => &event.calendar,
            Self::Task(task) => &task.calendar,
        }
    }
}

impl AgendaPanel {
    /// What `agenda` holds that isn't over at `now`.
    pub fn new(agenda: &Agenda, now: Timestamp) -> Self {
        let mut panel = Self {
            calendars: Vec::new(),
            items: Vec::new(),
            now,
            selected: 0,
            standing: None,
        };
        panel.show(agenda, now);
        panel
    }

    /// Shows `agenda` instead, with the same item highlighted if it is still there.
    pub fn show(&mut self, agenda: &Agenda, now: Timestamp) {
        let before = self.items.get(self.selected).cloned();
        self.now = now;
        self.calendars.clone_from(&agenda.calendars);
        let events = agenda.events.iter().filter(|event| event.ends() > now);
        let events = events.cloned().map(Item::Event);
        let tasks = agenda.tasks.iter().cloned().map(Item::Task);
        self.items = tasks.chain(events).collect();
        self.items
            .sort_by_key(|item| (item.band(now), item.moment()));
        let same = |item: &Item| before.as_ref().is_some_and(|old| old.key() == item.key());
        let last = self.items.len().saturating_sub(1);
        let found = self.items.iter().position(same);
        self.selected = found.unwrap_or(self.selected.min(last));
    }

    /// Highlights what `write` made or changed, if it is listed.
    pub fn highlight(&mut self, write: &Write) {
        let shows = |item: &Item| match (item, write) {
            (Item::Event(event), Write::Create(_, plan) | Write::Change(_, plan)) => {
                event.plan() == *plan
            }
            (Item::Task(task), Write::CreateTask(_, todo) | Write::ChangeTask(_, todo)) => {
                task.plan() == *todo
            }
            (Item::Event(_) | Item::Task(_), _) => false,
        };
        if let Some(index) = self.items.iter().position(shows) {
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
            KeyCode::Enter | KeyCode::Char('e') => {
                return self.choose(Chosen::Change, Chosen::ChangeTask);
            }
            KeyCode::Char('d') => return self.choose(Chosen::Delete, Chosen::DeleteTask),
            KeyCode::Char('t') => return Outcome::Done(Chosen::NewTask),
            KeyCode::Char('x') => return self.tick(),
            KeyCode::Down | KeyCode::Char('j') => Movement::Down,
            KeyCode::Up | KeyCode::Char('k') => Movement::Up,
            KeyCode::PageDown | KeyCode::Char(' ') => Movement::PageDown,
            KeyCode::PageUp => Movement::PageUp,
            KeyCode::Home | KeyCode::Char('g') => Movement::Top,
            KeyCode::End | KeyCode::Char('G') => Movement::Bottom,
            _ => return Outcome::Open,
        };
        self.selected = movement.index(self.selected, self.items.len());
        Outcome::Open
    }

    /// Does `event` or `task` with the highlighted item, whichever it is.
    fn choose(
        &self,
        event: impl FnOnce(Box<Event>) -> Chosen,
        task: impl FnOnce(Box<Task>) -> Chosen,
    ) -> Outcome<Chosen> {
        match self.items.get(self.selected).cloned() {
            Some(Item::Event(chosen)) => Outcome::Done(event(Box::new(chosen))),
            Some(Item::Task(chosen)) => Outcome::Done(task(Box::new(chosen))),
            None => Outcome::Open,
        }
    }

    /// Marks the highlighted task done or not, if it is one.
    fn tick(&self) -> Outcome<Chosen> {
        match self.items.get(self.selected) {
            Some(Item::Task(task)) => Outcome::Done(Chosen::Tick(Box::new(task.clone()))),
            Some(Item::Event(_)) | None => Outcome::Open,
        }
    }

    /// The day today.
    fn today(&self) -> Date {
        dates::local(self.now).date()
    }

    /// The day of the highlighted item, today for one that has none to come.
    fn day(&self) -> Date {
        let item = self.items.get(self.selected);
        match item.map(|item| item.band(self.now)) {
            Some(Band::Later(day)) => day,
            Some(Band::Overdue | Band::Today | Band::Undated | Band::Done) | None => self.today(),
        }
    }

    /// The name of the calendar with this `id`.
    fn calendar(&self, id: &str) -> &str {
        let mut calendars = self.calendars.iter();
        let calendar = calendars.find(|calendar| calendar.id == id);
        calendar.map_or("", |calendar| calendar.name.as_str())
    }

    /// The bands and items as rows, each with the item it shows.
    fn rows(&self, width: usize) -> Vec<(Option<usize>, Line<'static>)> {
        let mut rows = Vec::new();
        let items = self.items.iter().enumerate();
        let bands = items.chunk_by(|(_, item)| item.band(self.now));
        for (band, items) in &bands {
            rows.push((None, self.heading(band)));
            for (index, item) in items {
                rows.push((Some(index), self.row(item, width)));
            }
        }
        rows
    }

    /// The line above the items of `band`.
    fn heading(&self, band: Band) -> Line<'static> {
        let date = |day: Date| day.strftime("%A, %-d %B");
        let name = match band {
            Band::Overdue => "Overdue".to_owned(),
            Band::Today => format!("Today · {}", date(self.today())),
            Band::Undated => "To do, whenever".to_owned(),
            Band::Done => "Done today".to_owned(),
            Band::Later(day) if (day - self.today()).get_days() == 1 => {
                format!("Tomorrow · {}", date(day))
            }
            Band::Later(day) => date(day).to_string(),
        };
        Line::styled(format!("  {name}"), Style::new().fg(theme().accent))
    }

    /// One item: its hours or box to tick, title and more, then its calendar at the right.
    fn row(&self, item: &Item, width: usize) -> Line<'static> {
        let t = theme();
        let (when, title, about) = match item {
            Item::Event(event) => (hours(event), &event.title, about(event)),
            Item::Task(task) => (self.box_to_tick(task), &task.title, repeating(task)),
        };
        let done = matches!(item, Item::Task(task) if task.done);
        let room = width.saturating_sub(HOURS + CALENDAR + 4);
        let title = cut(title, room);
        let about = cut(&about, room - title.chars().count());
        let gap = room - title.chars().count() - about.chars().count();
        let calendar = cut(self.calendar(item.calendar()), CALENDAR);
        Line::from(vec![
            Span::styled(format!("{when:<HOURS$}"), Style::new().fg(t.dim)),
            Span::styled(title, Style::new().fg(if done { t.dim } else { t.fg })),
            Span::styled(about, Style::new().fg(t.dim)),
            Span::styled(
                format!("{:gap$}{calendar:>CALENDAR$}", ""),
                Style::new().fg(t.dim),
            ),
        ])
    }

    /// The box `task` is ticked off in, with the time it is due today or the day it was due before.
    fn box_to_tick(&self, task: &Task) -> String {
        let due = task.due.filter(|_| !task.done);
        let by = due.map_or_else(String::new, |due| {
            let there = dates::local(due.moment());
            match due {
                _ if there.date() < self.today() => there.strftime("%-d %b").to_string(),
                Due::At(_) => format!("by {}", there.strftime("%H:%M")),
                Due::Day(_) => String::new(),
            }
        });
        format!("{} {by}", if task.done { "☑" } else { "☐" })
    }
}

/// What to say of `event` after its title: its place, that it repeats, and how many are invited.
fn about(event: &Event) -> String {
    let place = event.place.as_ref();
    let place = place.map_or_else(String::new, |place| format!("  {place}"));
    let repeats = if event.repeats { REPEATS } else { "" };
    let invited = match event.guests {
        0 => String::new(),
        count => format!("  {}", guests(count)),
    };
    format!("{place}{repeats}{invited}")
}

/// What to say of `task` after its title: that it repeats.
fn repeating(task: &Task) -> String {
    task.time.map_or_else(String::new, |_| REPEATS.to_owned())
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
        self.render_items(Rect { height, ..list }, buf);
    }
}

impl AgendaPanel {
    /// The items, scrolled so that the highlighted one is in sight with the band above it.
    fn render_items(&self, area: Rect, buf: &mut Buffer) {
        if self.items.is_empty() {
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

    /// The calendar they are in.
    fn home() -> Vec<Calendar> {
        vec![Calendar {
            id: "home".to_owned(),
            name: "Home".to_owned(),
            events: true,
            tasks: true,
        }]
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
            calendars: home(),
            events: vec![
                event("York", days),
                event("Over", When::Hours(at(15, 9), at(15, 10))),
                choir,
                review,
            ],
            ..Agenda::default()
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




          enter change   n new event   t new task   d delete   x task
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
        let later = panel.items[1..].iter().filter_map(|item| match item {
            Item::Event(event) => Some(event.clone()),
            Item::Task(_) => None,
        });
        let agenda = Agenda {
            events: later.collect(),
            ..Agenda::default()
        };

        panel.show(&agenda, at(15, 12));

        let chosen = press(&mut panel, "d");
        let Some(Chosen::Delete(event)) = chosen else {
            panic!("{chosen:?}");
        };
        assert_eq!(event.title, "Review");
    }

    /// A task called `title`.
    fn task(title: &str, due: Option<Due>) -> Task {
        Task {
            calendar: "home".to_owned(),
            id: title.to_owned(),
            etag: None,
            title: title.to_owned(),
            due,
            time: None,
            done: false,
        }
    }

    /// A lunch, and a task of every kind, at noon on Monday 15 June.
    fn tasks() -> AgendaPanel {
        let day = |day| Some(Due::Day(date(2020, 6, day)));
        let done = Task {
            done: true,
            ..task("Done", day(15))
        };
        let tonight = Task {
            time: Some(0),
            ..task("Tonight", Some(Due::At(at(15, 18))))
        };
        let agenda = Agenda {
            calendars: home(),
            events: vec![event("Lunch", When::Hours(at(15, 13), at(15, 14)))],
            tasks: vec![
                task("Whenever", None),
                done,
                task("Late", day(12)),
                task("Missed", Some(Due::At(at(15, 11)))),
                task("Today", day(15)),
                tonight,
                task("Later", day(16)),
            ],
            window: None,
        };
        AgendaPanel::new(&agenda, at(15, 12))
    }

    #[test]
    fn tasks_are_listed_by_when_they_can_be_done() {
        let screen = render(66, 20, |area, buf| (&tasks()).render(area, buf));

        assert_snapshot!(screen, @"

          Coming up

          Overdue
        ▌ ☐ 12 Jun       Late                                   Home
          ☐ by 11:00     Missed                                 Home
          Today · Monday, 15 June
          ☐              Today                                  Home
          13:00 – 14:00  Lunch                                  Home
          ☐ by 18:00     Tonight  ↻                             Home
          To do, whenever
          ☐              Whenever                               Home
          Done today
          ☑              Done                                   Home
          Tomorrow · Tuesday, 16 June
          ☐              Later                                  Home


          enter change   n new event   t new task   d delete   x task
        ");
    }

    #[test]
    fn only_tasks_are_ticked_off() {
        let mut panel = tasks();

        let missed = press(&mut panel, "jx");
        let lunch = press(&mut panel, "jjx");

        let due = Some(Due::At(at(15, 11)));
        let expected = Chosen::Tick(Box::new(task("Missed", due)));
        assert_eq!((missed, lunch), (Some(expected), None));
    }
}
