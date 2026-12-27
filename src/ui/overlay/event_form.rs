//! The form for a new event or task, or a change to one: a line for each of its title, time and
//! place, and the calendar a new one goes in. Tasks have no place.

use ratatui::crossterm::event::{KeyCode, KeyEvent};
use ratatui::prelude::*;
use ratatui::widgets::Widget;

use super::{Edit, Outcome, draw_panel, panel_area};
use crate::calendar::Calendar;
use crate::ui::layout::line;
use crate::ui::movement::Movement;
use crate::ui::theme;

/// The panel's size.
const SIZE: (u16, u16) = (68, 11);

/// The columns before a field.
const LABEL: u16 = 10;

/// How many fields there can be.
const FIELDS: usize = 4;

/// The field of the calendar, chosen rather than typed.
const CALENDAR: usize = 3;

/// What a form asks about.
struct Sheet {
    /// The name of each field, `None` for one it does without.
    labels: [Option<&'static str>; FIELDS],

    /// The times that can be typed, by example.
    hint: &'static str,
}

/// The form for events.
const EVENT: Sheet = Sheet {
    labels: [Some("Title"), Some("When"), Some("Where"), Some("Calendar")],
    hint: "fri 12:00-13:00   tomorrow   2027-01-15 9:30   mon to wed",
};

/// The form for tasks.
const TASK: Sheet = Sheet {
    labels: [Some("Title"), Some("Due"), None, Some("List")],
    hint: "fri   tomorrow 17:00   2027-01-15   or blank for whenever",
};

/// The form.
pub struct EventForm {
    /// What it asks about.
    sheet: Sheet,

    /// The panel's title.
    title: String,

    /// What is typed in the title, time and place.
    typed: [String; CALENDAR],

    /// The calendars to choose from; none when the event stays in its own.
    calendars: Vec<Calendar>,

    /// The calendar chosen.
    calendar: usize,

    /// The field keys go to.
    field: usize,

    /// What is wrong with what was typed.
    trouble: Option<String>,
}

/// What was filled in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Filled {
    /// The title.
    pub title: String,

    /// The time, in words.
    pub when: String,

    /// The place, blank for none.
    pub place: String,

    /// The id of the calendar, `None` when there was none to choose.
    pub calendar: Option<String>,
}

impl EventForm {
    /// A form titled `title` that starts from `filled`, for an event in one of `calendars`.
    pub fn event(title: impl Into<String>, filled: Filled, calendars: Vec<Calendar>) -> Self {
        Self::new(EVENT, title.into(), filled, calendars)
    }

    /// The same for a task.
    pub fn task(title: impl Into<String>, filled: Filled, calendars: Vec<Calendar>) -> Self {
        Self::new(TASK, title.into(), filled, calendars)
    }

    /// The form that asks for what is on `sheet`.
    fn new(sheet: Sheet, title: String, filled: Filled, calendars: Vec<Calendar>) -> Self {
        let wanted = filled.calendar;
        let mut ids = calendars.iter().map(|calendar| Some(&calendar.id));
        let calendar = ids.position(|id| id == wanted.as_ref());
        Self {
            sheet,
            title,
            typed: [filled.title, filled.when, filled.place],
            calendar: calendar.unwrap_or_default(),
            calendars,
            field: 0,
            trouble: None,
        }
    }

    /// Says what is wrong with the field at `field` and goes back to it.
    pub fn refuse(&mut self, field: usize, trouble: impl Into<String>) {
        self.field = field;
        self.trouble = Some(trouble.into());
    }

    /// Applies a key: typing edits, Tab and the arrows move, Enter saves, Esc cancels.
    pub fn handle(&mut self, key: KeyEvent) -> Outcome<Filled> {
        let sideways = [
            (KeyCode::Left, Movement::Up),
            (KeyCode::Right, Movement::Down),
        ];
        let sideways = sideways.into_iter().find(|&(code, _)| code == key.code);
        if let Some((_, movement)) = sideways {
            if self.field == CALENDAR {
                self.calendar = movement.index(self.calendar, self.calendars.len());
            }
            return Outcome::Open;
        }
        match Edit::of(key) {
            Some(Edit::Cancel) => return Outcome::Cancelled,
            Some(Edit::Submit) => return Outcome::Done(self.filled()),
            Some(Edit::Next) => self.step(1),
            Some(Edit::Previous) => self.step(self.fields().len() - 1),
            Some(edit) => {
                if let Some(text) = self.typed.get_mut(self.field) {
                    edit.apply(text);
                    self.trouble = None;
                }
            }
            None => {}
        }
        Outcome::Open
    }

    /// Goes on by `count` fields, from the last to the first again.
    fn step(&mut self, count: usize) {
        let fields = self.fields();
        let at = fields.iter().position(|&(field, _)| field == self.field);
        self.field = fields[(at.unwrap_or_default() + count) % fields.len()].0;
    }

    /// The fields shown and their names.
    fn fields(&self) -> Vec<(usize, &'static str)> {
        let labels = self.sheet.labels.into_iter().enumerate();
        labels
            .filter_map(|(field, label)| Some((field, label?)))
            .filter(|&(field, _)| field != CALENDAR || !self.calendars.is_empty())
            .collect()
    }

    /// What is filled in now.
    fn filled(&self) -> Filled {
        let [title, when, place] = self.typed.each_ref().map(|text| text.trim().to_owned());
        let calendar = self.calendars.get(self.calendar);
        Filled {
            title,
            when,
            place,
            calendar: calendar.map(|calendar| calendar.id.clone()),
        }
    }

    /// What the field at `index` shows.
    fn text(&self, index: usize) -> String {
        if let Some(text) = self.typed.get(index) {
            return text.clone();
        }
        let calendar = self.calendars.get(self.calendar);
        let name = calendar.map_or("", |calendar| calendar.name.as_str());
        format!("‹ {name} ›")
    }

    /// Draws the field at `index`, called `label`, in `row`.
    fn render_field(&self, (index, label): (usize, &'static str), row: Rect, buf: &mut Buffer) {
        let t = theme();
        Line::styled(label, Style::new().fg(t.dim)).render(row, buf);
        let field = Rect {
            x: row.x + LABEL.min(row.width),
            width: row.width.saturating_sub(LABEL),
            ..row
        };
        let (tint, cursor) = if index == self.field {
            (t.selected, "▏")
        } else {
            (t.bg, "")
        };
        buf.set_style(field, Style::new().bg(tint));
        let text = vec![
            Span::styled(format!(" {}", self.text(index)), Style::new().fg(t.fg)),
            Span::styled(cursor, Style::new().fg(t.accent)),
        ];
        Line::from(text).render(field, buf);
    }
}

impl Widget for &EventForm {
    fn render(self, area: Rect, buf: &mut Buffer) {
        let t = theme();
        let inner = draw_panel(panel_area(area, SIZE.0, SIZE.1), &self.title, buf);
        for (offset, field) in (0..).zip(self.fields()) {
            self.render_field(field, line(inner, offset), buf);
        }
        let said = match &self.trouble {
            Some(trouble) => Line::styled(format!("✗ {trouble}"), Style::new().fg(t.error)),
            None => Line::styled(self.sheet.hint, Style::new().fg(t.dim)),
        };
        said.render(line(inner, 5), buf);
        let keys = "enter save   tab next   esc cancel";
        Line::styled(keys, Style::new().fg(t.dim)).render(line(inner, 7), buf);
    }
}

#[cfg(test)]
mod tests {
    use insta::assert_snapshot;

    use super::*;
    use crate::ui::test_support::render;

    /// A form for a lunch in one of two calendars, the second to begin with.
    fn form() -> EventForm {
        let calendar = |id: &str, name: &str| Calendar {
            id: id.to_owned(),
            name: name.to_owned(),
            events: true,
            tasks: false,
        };
        let filled = Filled {
            title: "Lunch".to_owned(),
            when: "fri 12:00".to_owned(),
            place: String::new(),
            calendar: Some("w".to_owned()),
        };
        let calendars = vec![calendar("h", "Home"), calendar("w", "Work")];
        EventForm::event("New event", filled, calendars)
    }

    /// What `keys` fill in.
    fn press(form: &mut EventForm, keys: &[KeyCode]) -> Option<Filled> {
        keys.iter()
            .fold(None, |_, &key| match form.handle(KeyEvent::from(key)) {
                Outcome::Done(filled) => Some(filled),
                Outcome::Open | Outcome::Cancelled => None,
            })
    }

    #[test]
    fn every_field_can_be_filled_in() {
        let keys = [
            KeyCode::Char('!'),
            KeyCode::BackTab,
            KeyCode::Left,
            KeyCode::Up,
            KeyCode::Char('X'),
            KeyCode::Enter,
        ];

        let filled = press(&mut form(), &keys).expect("filled in");

        let expected = Filled {
            title: "Lunch!".to_owned(),
            when: "fri 12:00".to_owned(),
            place: "X".to_owned(),
            calendar: Some("h".to_owned()),
        };
        assert_eq!(filled, expected);
    }

    #[test]
    fn trouble_takes_the_place_of_the_hint() {
        let mut form = form();
        form.refuse(1, "Not a time: fri 12:00");

        let screen = render(72, 16, |area, buf| (&form).render(area, buf));

        assert_snapshot!(screen, @"

        New event

        Title      Lunch
        When       fri 12:00▏
        Where
        Calendar   ‹ Work ›

        ✗ Not a time: fri 12:00

        enter save   tab next   esc cancel
        ");
    }

    #[test]
    fn a_task_is_asked_for_no_place() {
        let mut form = EventForm {
            sheet: TASK,
            ..form()
        };

        press(&mut form, &[KeyCode::Tab, KeyCode::Tab]);

        let screen = render(72, 12, |area, buf| (&form).render(area, buf));
        assert_snapshot!(screen, @"
        New event

        Title      Lunch
        Due        fri 12:00
        List       ‹ Work ›▏


        fri   tomorrow 17:00   2027-01-15   or blank for whenever
        ");
        assert_eq!(form.field, CALENDAR);
    }
}
