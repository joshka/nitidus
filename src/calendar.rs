//! Calendars: what is coming up, and creating, changing and deleting events.
//!
//! Mail goes through Himalaya, which has no calendars, so they have a server of their own over
//! `CalDAV` (RFC 4791), which [`webdav`] speaks in-process behind [`Server`].
//!
//! Every write names the version of the event it was made from, so one changed elsewhere meanwhile
//! is refused ([`ChangedMeanwhile`]) rather than overwritten.

mod account;
mod event;
mod object;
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
pub use self::worker::{Answer, Errand, Refused, Worker, Write};

/// How far back events are listed.
const BEHIND: SignedDuration = SignedDuration::from_hours(31 * 24);

/// How far ahead events are listed.
const AHEAD: SignedDuration = SignedDuration::from_hours(366 * 24);

/// A calendar events are in.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct Calendar {
    /// What the server knows it by.
    pub id: String,

    /// What it is called.
    pub name: String,
}

/// Everything listed at once.
#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
pub struct Agenda {
    /// The calendars, by name.
    pub calendars: Vec<Calendar>,

    /// Their events, the earliest first; each time a repeating one happens is its own.
    pub events: Vec<Event>,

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
    /// The calendars that can hold events.
    fn calendars(&mut self) -> Result<Vec<Calendar>>;

    /// The events of the calendar with this id that overlap `window`.
    fn events(&mut self, calendar: &str, window: Window) -> Result<Vec<Event>>;

    /// Adds an event to the calendar with this id.
    fn create(&mut self, calendar: &str, plan: &Plan) -> Result<()>;

    /// Makes `event` what `plan` says, leaving alone what they agree on.
    fn change(&mut self, event: &Event, plan: &Plan) -> Result<()>;

    /// Deletes `event`, every time it happens.
    fn delete(&mut self, event: &Event) -> Result<()>;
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
    for calendar in &calendars {
        events.extend(server.events(&calendar.id, window)?);
    }
    events.sort_by_cached_key(|event| (event.starts(), event.title.clone()));
    Ok(Agenda {
        calendars,
        events,
        window: Some(window),
    })
}

/// The server holds another version of the event than the one a write was made from.
#[derive(Debug)]
pub struct ChangedMeanwhile;

impl fmt::Display for ChangedMeanwhile {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("the event was changed or deleted elsewhere meanwhile")
    }
}

impl std::error::Error for ChangedMeanwhile {}
