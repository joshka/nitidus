//! The calendars on the screen: what is coming up, the form for an event, and how an invitation
//! fits in. They are the same whichever mail account is open.
//!
//! Nothing is shown as written before the server says so: unlike mail, a write may be refused
//! because someone else changed the event, and guests may be told about it at once. What couldn't
//! be written stays in its form, to try again.

use std::time::{Duration, Instant};

use jiff::civil::Date;
use jiff::{Timestamp, ZonedDateTime};
use ratatui::crossterm::event::KeyEvent;

use super::finder::Found;
use super::overlay::{ConfirmFor, Overlay};
use super::{App, when};
use crate::calendar::{
    Agenda, Answer, CalendarAccount, Errand, Event, Plan, Refused, Worker, Write,
};
use crate::mail::{Invitation, Reach};
use crate::ui::agenda::{AgendaPanel, Chosen, guests};
use crate::ui::dates;
use crate::ui::overlay::{Confirm, EventForm, Filled, Outcome};
use crate::ui::reader::Fit;

/// How long a listing is good for.
const LIST_EVERY: Duration = Duration::from_secs(300);

/// The fields of the form that can be wrong.
const TITLE: usize = 0;

/// See [`TITLE`].
const WHEN: usize = 1;

/// The calendars and what is being asked about them.
#[derive(Default)]
pub struct Planner {
    /// Where they are and the thread that reaches them, `None` without any in the settings.
    open: Option<(CalendarAccount, Worker)>,

    /// Everything as last listed.
    agenda: Agenda,

    /// When it was last asked for.
    asked: Option<Instant>,

    /// Why the last listing failed.
    trouble: Option<String>,

    /// How many listings and writes haven't been answered.
    listing: usize,

    /// See [`Self::listing`].
    writing: usize,

    /// The change the open form or question is about, `None` for a new event.
    changing: Option<Box<Event>>,

    /// What was just written, to highlight once it is listed.
    wrote: Option<Plan>,
}

impl Planner {
    /// The calendars of `account`, showing `kept` until they are listed.
    fn new(account: CalendarAccount, kept: Agenda) -> Self {
        let worker = Worker::start(&account);
        Self {
            open: Some((account, worker)),
            agenda: kept,
            ..Self::default()
        }
    }

    /// Whether the server still has something to do.
    #[cfg(test)]
    pub(super) fn is_busy(&self) -> bool {
        self.listing + self.writing > 0
    }

    /// Whether a write is on its way.
    pub(super) fn is_writing(&self) -> bool {
        self.writing > 0
    }

    /// Asks for `errand`.
    fn send(&mut self, errand: Errand) {
        let Some((_, worker)) = &self.open else {
            return;
        };
        match errand {
            Errand::List => {
                self.listing += 1;
                self.asked = Some(Instant::now());
            }
            Errand::Write(_) => self.writing += 1,
        }
        worker.send(errand);
    }

    /// What the panel says of how current it is.
    fn standing(&self) -> Option<String> {
        if self.writing > 0 {
            Some("saving…".to_owned())
        } else if self.trouble.is_some() {
            Some("offline, as last listed".to_owned())
        } else if self.agenda.window.is_none() {
            Some("listing…".to_owned())
        } else {
            None
        }
    }

    /// How `invitation` fits in with the rest of its day, `None` when that isn't known.
    pub(super) fn fit(&self, invitation: &Invitation) -> Option<Fit> {
        let window = self.agenda.window?;
        let when = invitation.when?;
        let (start, end) = when.bounds();
        if start < window.from || end > window.until {
            return None;
        }
        let day = dates::local(start).date();
        let others = self.agenda.events.iter().filter(|event| {
            let same = event.uid.is_some() && event.uid == invitation.uid;
            !same && (event.is_on(day) || event.clashes_with(when))
        });
        let (clashes, rest) = others.partition::<Vec<_>, _>(|event| event.clashes_with(when));
        let told = |events: Vec<&Event>| events.into_iter().map(brief).collect();
        Some(Fit {
            clashes: told(clashes),
            rest: told(rest),
        })
    }
}

/// `event` by its time of day and title.
fn brief(event: &Event) -> String {
    format!("{} {}", dates::hours(event.when), event.title)
}

impl App {
    /// Takes up the calendars the settings name now, if they are others than before.
    pub(super) fn take_up_calendars(&mut self) {
        let before = self.planner.open.as_ref().map(|(account, _)| account);
        if before == self.settings.calendar.as_ref() {
            return;
        }
        self.planner = match self.settings.calendar.clone() {
            None => Planner::default(),
            Some(account) => {
                let kept = self.boxes.store.agenda(&account.source());
                let kept = self.boxes.settle(kept).unwrap_or_default();
                Planner::new(account, kept)
            }
        };
    }

    /// Lists the calendars again when the last listing has aged, and takes in what was answered.
    pub(super) fn keep_calendars(&mut self) {
        while let Some(answer) = self.next_calendar_answer() {
            self.on_calendar_answer(answer);
        }
        let fresh = |asked: Instant| asked.elapsed() < LIST_EVERY;
        if self.planner.listing == 0 && !self.planner.asked.is_some_and(fresh) {
            self.planner.send(Errand::List);
        }
    }

    /// The next answer from the calendar server.
    fn next_calendar_answer(&self) -> Option<Answer> {
        let (_, worker) = self.planner.open.as_ref()?;
        worker.try_recv()
    }

    /// Lists the calendars now.
    pub(super) fn list_calendars(&mut self) {
        self.planner.send(Errand::List);
    }

    /// Takes in what the calendar server said.
    fn on_calendar_answer(&mut self, answer: Answer) {
        match answer {
            Answer::Listed(agenda) => self.calendars_listed(agenda),
            Answer::NotListed(error) => {
                self.planner.listing -= 1;
                if matches!(self.overlay, Some(Overlay::Agenda(_))) {
                    self.error(format!("Calendars: {error}"));
                }
                self.planner.trouble = Some(error);
            }
            Answer::Wrote(write) => {
                self.planner.writing -= 1;
                self.info(written(&write));
                self.planner.wrote = match write {
                    Write::Create(_, plan) | Write::Change(_, plan) => Some(plan),
                    Write::Delete(_) => None,
                };
                self.planner.send(Errand::List);
            }
            Answer::NotWritten(write, why) => {
                self.planner.writing -= 1;
                self.not_written(write, why);
            }
        }
        self.show_agenda();
    }

    /// Everything was listed: keep it for next time.
    fn calendars_listed(&mut self, agenda: Agenda) {
        self.planner.listing -= 1;
        self.planner.trouble = None;
        if let Some((account, _)) = &self.planner.open {
            let kept = self.boxes.store.keep_agenda(&account.source(), &agenda);
            self.boxes.settle(kept);
        }
        self.planner.agenda = agenda;
        self.show_agenda();
        if let Some(plan) = self.planner.wrote.take()
            && let Some(Overlay::Agenda(panel)) = &mut self.overlay
        {
            panel.highlight(&plan);
        }
    }

    /// A write wasn't done. One that may be tried again goes back in its form.
    fn not_written(&mut self, write: Write, why: Refused) {
        self.planner.send(Errand::List);
        match why {
            Refused::Changed => {
                let title = title(&write).to_owned();
                self.error(format!(
                    "{title} was changed or deleted elsewhere meanwhile, so nothing was written"
                ));
            }
            Refused::Failed(error, reach) => {
                let sure = match reach {
                    Reach::Lost => " (it may have been written; check before trying again)",
                    Reach::Refused | Reach::Unreached => "",
                };
                self.error(format!("Calendar: {error}{sure}"));
                if matches!(self.overlay, None | Some(Overlay::Agenda(_))) {
                    self.fill_in_again(write);
                }
            }
        }
    }

    /// Opens the form `write` came from.
    fn fill_in_again(&mut self, write: Write) {
        match write {
            Write::Create(calendar, plan) => self.open_event_form(None, &plan, Some(calendar)),
            Write::Change(event, plan) => self.open_event_form(Some(event), &plan, None),
            Write::Delete(_) => {}
        }
    }

    /// The calendar's commands, none without calendars.
    pub(super) fn calendar_commands(&self) -> Vec<(String, Found)> {
        if self.planner.open.is_none() {
            return Vec::new();
        }
        vec![
            (format!("{:<34}{:>8}", "Calendar", "g c"), Found::Calendar),
            ("New event".to_owned(), Found::NewEvent),
        ]
    }

    /// Whether there are calendars.
    pub(super) fn has_calendars(&self) -> bool {
        self.planner.open.is_some()
    }

    /// Shows what is coming up, listing it again if that was a while ago.
    pub(super) fn open_agenda(&mut self) {
        let panel = AgendaPanel::new(&self.planner.agenda, Timestamp::now());
        self.overlay = Some(Overlay::Agenda(panel));
        if self.planner.trouble.is_some() && self.planner.listing == 0 {
            self.list_calendars();
        }
        self.show_agenda();
    }

    /// Brings the open panel up to date.
    fn show_agenda(&mut self) {
        if let Some(Overlay::Agenda(panel)) = &mut self.overlay {
            panel.show(&self.planner.agenda, Timestamp::now());
            panel.standing = self.planner.standing();
        }
    }

    /// A key for the panel.
    pub(super) fn on_agenda_key(&mut self, mut panel: AgendaPanel, key: KeyEvent) {
        match panel.handle(key) {
            Outcome::Open => self.overlay = Some(Overlay::Agenda(panel)),
            Outcome::Cancelled => {}
            Outcome::Done(Chosen::New(day)) => self.new_event(day),
            Outcome::Done(Chosen::Change(event)) => {
                let plan = event.plan();
                self.open_event_form(Some(event), &plan, None);
            }
            Outcome::Done(Chosen::Delete(event)) => {
                let question = format!("Delete {}{}?", event.title, touching(&event));
                let delete = ConfirmFor::Calendar(Write::Delete(event));
                self.overlay = Some(Overlay::Confirm(Confirm::new(question), delete));
            }
        }
    }

    /// Opens the form for a new event on `day`.
    pub(super) fn new_event(&mut self, day: Date) {
        if self.planner.agenda.calendars.is_empty() {
            self.error("The calendars haven't been listed yet");
            return;
        }
        let filled = Filled {
            title: String::new(),
            when: format!("{day} "),
            place: String::new(),
            calendar: None,
        };
        self.planner.changing = None;
        self.show_event_form(filled);
    }

    /// Opens the form saying `plan`, for a change to `event` or a new one in `calendar`.
    fn open_event_form(
        &mut self,
        event: Option<Box<Event>>,
        plan: &Plan,
        calendar: Option<String>,
    ) {
        self.planner.changing = event;
        self.show_event_form(Filled {
            title: plan.title.clone(),
            when: when::written(plan.when),
            place: plan.place.clone().unwrap_or_default(),
            calendar,
        });
    }

    /// Shows the form with `filled` in it.
    fn show_event_form(&mut self, filled: Filled) {
        let (title, calendars) = match &self.planner.changing {
            Some(event) => (format!("Change event{}", touching(event)), Vec::new()),
            None => (
                "New event".to_owned(),
                self.planner.agenda.calendars.clone(),
            ),
        };
        let form = EventForm::new(title, filled, calendars);
        self.overlay = Some(Overlay::Event(form));
    }

    /// A key for the form.
    pub(super) fn on_event_key(&mut self, mut form: EventForm, key: KeyEvent) {
        let filled = match form.handle(key) {
            Outcome::Open => return self.overlay = Some(Overlay::Event(form)),
            Outcome::Cancelled => return,
            Outcome::Done(filled) => filled,
        };
        match self.planned(&filled) {
            Ok(Some(write)) => self.write_or_ask(write),
            Ok(None) => self.info("Nothing to change"),
            Err((field, trouble)) => {
                form.refuse(field, trouble);
                self.overlay = Some(Overlay::Event(form));
            }
        }
    }

    /// The write that `filled` asks for, `None` when it changes nothing, or the field that is wrong
    /// and why.
    fn planned(&self, filled: &Filled) -> Result<Option<Write>, (usize, String)> {
        if filled.title.is_empty() {
            return Err((TITLE, "It needs a title".to_owned()));
        }
        let changing = self.planner.changing.as_ref();
        let same = changing.filter(|event| when::written(event.when) == filled.when);
        let when = match same {
            Some(event) => event.when,
            None => when::span(&filled.when, &ZonedDateTime::now())
                .ok_or_else(|| (WHEN, format!("Not a time: {}", filled.when)))?,
        };
        let plan = Plan {
            title: filled.title.clone(),
            when,
            place: (!filled.place.is_empty()).then(|| filled.place.clone()),
        };
        let Some(event) = changing else {
            let calendar = filled.calendar.clone().unwrap_or_default();
            return Ok(Some(Write::Create(calendar, plan)));
        };
        if event.repeats && when != event.when {
            let trouble = "An event that repeats can't be moved from here";
            return Err((WHEN, trouble.to_owned()));
        }
        let differs = plan != event.plan();
        Ok(differs.then(|| Write::Change(event.clone(), plan)))
    }

    /// Does `write`, asking first when it reaches further than the one event shown.
    fn write_or_ask(&mut self, write: Write) {
        let reach = match &write {
            Write::Change(event, _) => touching(event),
            Write::Create(..) | Write::Delete(_) => String::new(),
        };
        if reach.is_empty() {
            self.write_calendar(write);
            return;
        }
        let question = Confirm::new(format!("Change {}{reach}?", title(&write)));
        self.overlay = Some(Overlay::Confirm(question, ConfirmFor::Calendar(write)));
    }

    /// Does `write`, with the calendar open to see it arrive.
    pub(super) fn write_calendar(&mut self, write: Write) {
        self.info(format!("Saving {}…", title(&write)));
        self.planner.send(Errand::Write(write));
        self.open_agenda();
    }
}

/// Whom and what else a write to `event` touches, to say after its name; blank when nothing.
fn touching(event: &Event) -> String {
    let every = if event.repeats {
        ", every time it repeats"
    } else {
        ""
    };
    let told = match event.guests {
        0 => String::new(),
        count => format!(" ({} may be told)", guests(count)),
    };
    format!("{every}{told}")
}

/// What the event of `write` is called.
fn title(write: &Write) -> &str {
    match write {
        Write::Create(_, plan) => &plan.title,
        Write::Change(event, _) | Write::Delete(event) => &event.title,
    }
}

/// What `write` did.
fn written(write: &Write) -> String {
    match write {
        Write::Create(_, plan) => format!("Added {}, {}", plan.title, dates::span(plan.when)),
        Write::Change(_, plan) => format!("Changed {}, {}", plan.title, dates::span(plan.when)),
        Write::Delete(event) => format!("Deleted {}", event.title),
    }
}

#[cfg(test)]
mod tests {
    use ratatui::crossterm::event::KeyCode;
    use tempfile::TempDir;

    use super::super::tests::{app, press, screen};
    use super::*;
    use crate::demo;

    /// The app with the demo's calendars listed.
    fn planning() -> (TempDir, App) {
        let (dir, mut app) = app();
        app.settings.calendar = Some(demo::calendars().expect("the calendars"));
        app.take_up_calendars();
        wait(&mut app);
        (dir, app)
    }

    /// Takes in answers until the calendar server has nothing left to do, or ten seconds pass.
    fn wait(app: &mut App) {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            app.keep_calendars();
            if !app.planner.is_busy() || Instant::now() > deadline {
                return;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// Presses the keys that aren't characters.
    fn tap(app: &mut App, keys: &[KeyCode]) {
        for &key in keys {
            app.on_key(KeyEvent::from(key));
        }
    }

    /// Replaces what the form's field holds.
    fn fill(app: &mut App, text: &str) {
        let mut erase = KeyEvent::from(KeyCode::Char('u'));
        erase.modifiers = ratatui::crossterm::event::KeyModifiers::CONTROL;
        app.on_key(erase);
        press(app, text);
    }

    /// Fills in and saves a new event tomorrow at noon.
    fn add_talk(app: &mut App) {
        press(app, "gcn");
        press(app, "A talk");
        tap(app, &[KeyCode::Tab]);
        fill(app, "tomorrow 12:00-13:00");
        tap(app, &[KeyCode::Enter]);
        wait(app);
    }

    /// The listed event called `title`.
    fn listed(app: &App, title: &str) -> Option<Event> {
        let mut events = app.planner.agenda.events.iter();
        events.find(|event| event.title == title).cloned()
    }

    #[test]
    fn an_event_is_added_and_kept_for_next_time() {
        let (_dir, mut app) = planning();

        add_talk(&mut app);

        let screen = screen(&mut app);
        assert!(listed(&app, "A talk").is_some(), "{screen}");
        assert!(screen.contains("▌ 12:00 – 13:00  A talk"), "{screen}");
        let source = app.settings.calendar.as_ref().expect("calendars").source();
        let kept = app.boxes.store.agenda(&source).expect("kept");
        assert_eq!(kept, app.planner.agenda);
    }

    #[test]
    fn a_time_that_cannot_be_read_keeps_the_form_open() {
        let (_dir, mut app) = planning();
        press(&mut app, "gcn");
        press(&mut app, "A talk");
        tap(&mut app, &[KeyCode::Tab]);
        fill(&mut app, "soonish");

        tap(&mut app, &[KeyCode::Enter]);

        let screen = screen(&mut app);
        assert!(screen.contains("Not a time: soonish"), "{screen}");
        assert!(screen.contains("A talk"), "{screen}");
    }

    #[test]
    fn an_event_changed_elsewhere_is_not_overwritten() {
        let (_dir, mut app) = planning();
        add_talk(&mut app);
        let old = listed(&app, "A talk").expect("the talk");
        let called = |title: &str| Plan {
            title: title.to_owned(),
            ..old.plan()
        };
        app.write_calendar(Write::Change(Box::new(old.clone()), called("Theirs")));
        wait(&mut app);

        app.write_calendar(Write::Change(Box::new(old.clone()), called("Ours")));
        wait(&mut app);

        let screen = screen(&mut app);
        assert!(screen.contains("changed or deleted elsewhere"), "{screen}");
        assert!(listed(&app, "Theirs").is_some() && listed(&app, "Ours").is_none());
    }

    #[test]
    fn a_change_guests_may_hear_of_is_asked_about_first() {
        let (_dir, mut app) = planning();
        let retro = listed(&app, "Compiler retro").expect("the retro");
        let plan = Plan {
            title: "Retro".to_owned(),
            ..retro.plan()
        };
        app.write_or_ask(Write::Change(Box::new(retro), plan));

        let screen = screen(&mut app);
        let sent = app.planner.is_writing();
        press(&mut app, "y");
        wait(&mut app);

        assert!(
            screen.contains("(2 guests may be told)") && !sent,
            "{screen}"
        );
        assert!(listed(&app, "Retro").is_some());
    }

    #[test]
    fn an_invitation_is_told_what_it_clashes_with_and_what_else_is_on() {
        let (_dir, app) = planning();
        let dentist = listed(&app, "Dentist").expect("the dentist");
        let day = dates::local(dentist.starts()).strftime("%Y%m%d");
        let invitation = Invitation::read(&format!(
            "BEGIN:VCALENDAR\r\nMETHOD:REQUEST\r\nBEGIN:VEVENT\r\nUID:review@x.test\r\n\
             DTSTART:{day}T100000\r\nDTEND:{day}T110000\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n"
        ));

        let fit = app.planner.fit(&invitation.expect("an invitation"));

        let expected = Fit {
            clashes: vec!["10:30–11:15 Dentist".to_owned()],
            rest: vec![
                "09:15–09:30 Standup".to_owned(),
                "12:30–13:30 Lunch with Barbara".to_owned(),
            ],
        };
        assert_eq!(fit, Some(expected));
    }

    #[test]
    fn a_repeating_event_is_not_moved() {
        let (_dir, mut app) = planning();
        app.planner.changing = listed(&app, "Choir").map(Box::new);
        let filled = Filled {
            title: "Choir".to_owned(),
            when: "tomorrow".to_owned(),
            place: String::new(),
            calendar: None,
        };

        let refused = app.planned(&filled).expect_err("a refusal");

        assert_eq!(refused.0, WHEN);
    }

    #[test]
    fn what_could_not_be_written_is_there_to_try_again() {
        let (_dir, mut app) = planning();
        let account = app.settings.calendar.as_mut().expect("calendars");
        account.server = "http://127.0.0.1:9/".to_owned();
        let kept = app.planner.agenda.clone();
        app.take_up_calendars();
        app.planner.agenda = kept;

        add_talk(&mut app);

        assert!(matches!(app.overlay, Some(Overlay::Event(_))));
        assert!(screen(&mut app).contains("A talk"));
    }

    #[test]
    fn without_calendars_nothing_offers_them() {
        let (_dir, mut app) = app();

        press(&mut app, "gc");

        assert!(app.overlay.is_none());
        assert_eq!(app.calendar_commands(), []);
    }
}
