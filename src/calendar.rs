//! Calendars: what is coming up, creating, changing and deleting events, and ticking off tasks.
//!
//! Mail goes through Himalaya, which has no calendars, so they have a server of their own over
//! `CalDAV` (RFC 4791), which [`webdav`] speaks in-process behind [`Server`].
//!
//! Every write names the version of the event it was made from, so one changed elsewhere meanwhile
//! is refused ([`ChangedMeanwhile`]) rather than overwritten.

mod account;
mod event;
mod object;
mod task;
mod todo;
mod webdav;
mod worker;

#[cfg(test)]
mod tests;

use std::fmt;

use anyhow::Result;
use jiff::{SignedDuration, Timestamp};
use serde::{Deserialize, Serialize};

pub use self::account::{CalendarAccount, Password};
pub use self::event::{Event, Plan};
pub use self::task::{Due, Task, Todo};
pub use self::worker::{Answer, Errand, Refused, Worker, Write};

/// How far back events are listed.
const BEHIND: SignedDuration = SignedDuration::from_hours(31 * 24);

/// How far ahead events are listed.
const AHEAD: SignedDuration = SignedDuration::from_hours(366 * 24);

/// A calendar events or tasks are in.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct Calendar {
    /// What the server knows it by.
    pub id: String,

    /// What it is called.
    pub name: String,

    /// Whether events may go in it. Servers often keep tasks in calendars of their own.
    #[serde(default = "yes")]
    pub events: bool,

    /// Whether tasks may go in it.
    #[serde(default)]
    pub tasks: bool,
}

/// What a calendar kept by an earlier nitidus holds, which listed only those for events.
const fn yes() -> bool {
    true
}

/// Everything listed at once.
#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
pub struct Agenda {
    /// The calendars, by name.
    pub calendars: Vec<Calendar>,

    /// Their events, the earliest first; each time a repeating one happens is its own.
    pub events: Vec<Event>,

    /// What is to be done, and what was done today, in no order.
    #[serde(default)]
    pub tasks: Vec<Task>,

    /// The moments listed between, `None` before the first listing.
    pub window: Option<Window>,
}

/// The time from one moment until another.
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct Window {
    /// The first moment in it.
    pub from: Timestamp,

    /// The first moment after it.
    pub until: Timestamp,
}

impl Window {
    /// What is listed at `now`.
    pub fn around(now: Timestamp) -> Self {
        Self {
            from: now.checked_sub(BEHIND).unwrap_or(Timestamp::MIN),
            until: now.checked_add(AHEAD).unwrap_or(Timestamp::MAX),
        }
    }
}

/// A way to reach the calendars.
trait Server {
    /// The calendars that can hold events or tasks.
    fn calendars(&mut self) -> Result<Vec<Calendar>>;

    /// The events of the calendar with this id that overlap `window`.
    fn events(&mut self, calendar: &str, window: Window) -> Result<Vec<Event>>;

    /// The tasks of the calendar with this id that are due until the end of `window`, or whenever.
    fn tasks(&mut self, calendar: &str, window: Window) -> Result<Vec<Task>>;

    /// Adds an event to the calendar with this id.
    fn create(&mut self, calendar: &str, plan: &Plan) -> Result<()>;

    /// Makes `event` what `plan` says, leaving alone what they agree on.
    fn change(&mut self, event: &Event, plan: &Plan) -> Result<()>;

    /// Deletes `event`, every time it happens.
    fn delete(&mut self, event: &Event) -> Result<()>;

    /// Adds a task to the calendar with this id.
    fn create_task(&mut self, calendar: &str, todo: &Todo) -> Result<()>;

    /// Makes `task` what `todo` says, leaving alone what they agree on.
    fn change_task(&mut self, task: &Task, todo: &Todo) -> Result<()>;

    /// Deletes `task`, every time it is to be done.
    fn delete_task(&mut self, task: &Task) -> Result<()>;

    /// Marks `task` done, or to be done again if it was done.
    fn tick(&mut self, task: &Task) -> Result<()>;
}

/// The way to the calendars of `account`.
fn server(account: &CalendarAccount) -> Box<dyn Server> {
    Box::new(webdav::Webdav::new(account.clone()))
}

/// Lists everything in `window`.
fn list(server: &mut dyn Server, window: Window) -> Result<Agenda> {
    let mut calendars = server.calendars()?;
    calendars.sort_by_cached_key(|calendar| calendar.name.to_lowercase());
    let mut events = Vec::new();
    let mut tasks = Vec::new();
    for calendar in &calendars {
        if calendar.events {
            events.extend(server.events(&calendar.id, window)?);
        }
        if calendar.tasks {
            tasks.extend(server.tasks(&calendar.id, window)?);
        }
    }
    events.sort_by_cached_key(|event| (event.starts(), event.title.clone()));
    Ok(Agenda {
        calendars,
        events,
        tasks,
        window: Some(window),
    })
}

/// The server holds another version of the event or task than the one a write was made from.
#[derive(Debug)]
pub struct ChangedMeanwhile;

impl fmt::Display for ChangedMeanwhile {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("it was changed or deleted elsewhere meanwhile")
    }
}

impl std::error::Error for ChangedMeanwhile {}
