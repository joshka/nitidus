//! The calendars over `CalDAV`, spoken in-process through io-webdav.

use std::collections::BTreeSet;

use anyhow::{Context, Result, anyhow, bail};
use io_http::rfc7617::basic::HttpAuthBasic;
use io_webdav::client::{WebdavClientStd, WebdavClientStdConnectOptions, WebdavClientStdError};
use io_webdav::rfc4791::item::CaldavItemEntry;
use io_webdav::rfc4918::WebdavAuth;
use io_webdav::rfc4918::follow_redirects::WebdavFollowRedirectsError;
use io_webdav::rfc4918::send::WebdavSendError;
use jiff::{Timestamp, ZonedDateTime};
use url::Url;

use super::{
    Calendar, CalendarAccount, ChangedMeanwhile, Event, Plan, Server, Task, Todo, Window, object,
    todo,
};

/// What a calendar says it holds when it holds events.
const EVENTS: &str = "VEVENT";

/// See [`EVENTS`].
const TASKS: &str = "VTODO";

/// The answers to a write whose event is not the one it was made from: gone, or another version.
const CHANGED: [u16; 3] = [404, 410, 412];

/// A session with the server, opened once it is needed.
pub struct Webdav {
    /// Where the calendars are.
    account: CalendarAccount,

    /// The open connection, `None` before the first request and after one that failed.
    client: Option<WebdavClientStd>,
}

impl Webdav {
    /// A session with `account`, not connected yet.
    pub fn new(account: CalendarAccount) -> Self {
        Self {
            account,
            client: None,
        }
    }

    /// Runs `request` over the connection, which is given up when it fails.
    fn ask<T>(
        &mut self,
        request: impl FnOnce(&mut WebdavClientStd) -> Result<T, WebdavClientStdError>,
    ) -> Result<T> {
        let mut client = match self.client.take() {
            Some(client) => client,
            None => connect(&self.account)?,
        };
        let answer = request(&mut client).map_err(explain)?;
        self.client = Some(client);
        Ok(answer)
    }

    /// What `filter` finds in the calendar with this id.
    fn items(&mut self, calendar: &str, filter: &str) -> Result<BTreeSet<CaldavItemEntry>> {
        let listed = self.ask(|client| client.list_items(calendar, filter))?;
        if listed.truncated {
            bail!("the server listed only some of what is in a calendar");
        }
        Ok(listed.items)
    }

    /// Adds to `calendar` what `make` writes under a new name at a moment.
    fn add(
        &mut self,
        calendar: &str,
        make: impl FnOnce(&str, Timestamp) -> Result<String>,
    ) -> Result<()> {
        let now = Timestamp::now();
        let uid = object::new_uid(now);
        let text = make(&uid, now)?.into_bytes();
        let id = format!("{uid}.ics");
        self.ask(|client| client.create_item(calendar, &id, text))?;
        Ok(())
    }

    /// Deletes what is at `id` in `calendar`, if it is still at `version`.
    fn remove(&mut self, calendar: &str, id: &str, version: &str) -> Result<()> {
        self.ask(|client| client.delete_item(calendar, id, Some(version)))
    }

    /// Makes what is at `id` in `calendar` what `edit` makes of it, if it is still at `version`.
    fn rewrite(
        &mut self,
        calendar: &str,
        id: &str,
        version: &str,
        edit: impl FnOnce(&str) -> Result<String>,
    ) -> Result<()> {
        let held = self.ask(|client| client.read_item(calendar, id))?;
        if held.etag.as_deref() != Some(version) {
            return Err(ChangedMeanwhile.into());
        }
        let text = String::from_utf8(held.data).context("the event isn't text")?;
        let changed = edit(&text)?.into_bytes();
        self.ask(|client| client.update_item(calendar, id, changed, Some(version)))?;
        Ok(())
    }
}

impl Server for Webdav {
    fn calendars(&mut self) -> Result<Vec<Calendar>> {
        let listed = self.ask(WebdavClientStd::list_calendars)?;
        let calendars = listed.into_iter().map(|calendar| {
            let holds = |kind| calendar.components.is_empty() || calendar.components.contains(kind);
            Calendar {
                events: holds(EVENTS),
                tasks: holds(TASKS),
                name: calendar.display_name.unwrap_or_else(|| calendar.id.clone()),
                id: calendar.id,
            }
        });
        let calendars = calendars.filter(|calendar| calendar.events || calendar.tasks);
        Ok(calendars.collect())
    }

    fn events(&mut self, calendar: &str, window: Window) -> Result<Vec<Event>> {
        let items = self.items(calendar, &overlapping(window))?;
        let events = items.into_iter().flat_map(|item| {
            let text = String::from_utf8_lossy(&item.data);
            let events = object::read(&text, window).into_iter();
            events.map(move |event| Event {
                calendar: calendar.to_owned(),
                id: item.id.clone(),
                etag: item.etag.clone(),
                ..event
            })
        });
        Ok(events.collect())
    }

    fn tasks(&mut self, calendar: &str, window: Window) -> Result<Vec<Task>> {
        // Which are done is left to nitidus, as servers disagree on finding what isn't said.
        let filter = format!("<C:comp-filter name=\"{TASKS}\"/>");
        let items = self.items(calendar, &filter)?;
        let now = ZonedDateTime::now();
        let tasks = items.into_iter().flat_map(|item| {
            let text = String::from_utf8_lossy(&item.data);
            let tasks = todo::read(&text, window, &now).into_iter();
            tasks.map(move |task| Task {
                calendar: calendar.to_owned(),
                id: item.id.clone(),
                etag: item.etag.clone(),
                ..task
            })
        });
        Ok(tasks.collect())
    }

    fn create(&mut self, calendar: &str, plan: &Plan) -> Result<()> {
        self.add(calendar, |uid, now| object::write(plan, uid, now))
    }

    fn change(&mut self, event: &Event, plan: &Plan) -> Result<()> {
        self.rewrite(
            &event.calendar,
            &event.id,
            version(event.etag.as_ref())?,
            |held| object::change(held, &event.plan(), plan, Timestamp::now()),
        )
    }

    fn delete(&mut self, event: &Event) -> Result<()> {
        self.remove(&event.calendar, &event.id, version(event.etag.as_ref())?)
    }

    fn create_task(&mut self, calendar: &str, todo: &Todo) -> Result<()> {
        self.add(calendar, |uid, now| todo::write(todo, uid, now))
    }

    fn change_task(&mut self, task: &Task, todo: &Todo) -> Result<()> {
        self.rewrite(
            &task.calendar,
            &task.id,
            version(task.etag.as_ref())?,
            |held| todo::change(held, task, todo, Timestamp::now()),
        )
    }

    fn delete_task(&mut self, task: &Task) -> Result<()> {
        self.remove(&task.calendar, &task.id, version(task.etag.as_ref())?)
    }

    fn tick(&mut self, task: &Task) -> Result<()> {
        self.rewrite(
            &task.calendar,
            &task.id,
            version(task.etag.as_ref())?,
            |held| todo::tick(held, task, Timestamp::now()),
        )
    }
}

/// The version a write names, from the one listed. Without one, a change made elsewhere could be
/// lost.
fn version(listed: Option<&String>) -> Result<&str> {
    let version = listed.map(String::as_str);
    version.context("the server gives events no versions, so changing one isn't safe")
}

/// Signs in to `account` and finds where its calendars are.
fn connect(account: &CalendarAccount) -> Result<WebdavClientStd> {
    let url: Url = account
        .server
        .parse()
        .with_context(|| format!("the calendar server {:?} is no address", account.server))?;
    let password = account.password.read()?;
    let auth = WebdavAuth::Basic(HttpAuthBasic::new(account.username.clone(), password));
    let host = url.host_str().unwrap_or_default().to_owned();
    let mut client = WebdavClientStd::connect(&url, auth, WebdavClientStdConnectOptions::default())
        .with_context(|| format!("connect {host}"))?;
    client.calendar_home_set().map_err(explain)?;
    Ok(client)
}

/// The filter for events that overlap `window`.
fn overlapping(window: Window) -> String {
    let time = |moment: Timestamp| moment.strftime("%Y%m%dT%H%M%SZ").to_string();
    format!(
        "<C:comp-filter name=\"{EVENTS}\"><C:time-range start=\"{}\" end=\"{}\"/></C:comp-filter>",
        time(window.from),
        time(window.until)
    )
}

/// `error` in words that say what to do about it, where there is something.
fn explain(error: WebdavClientStdError) -> anyhow::Error {
    match status(&error) {
        Some(status) if CHANGED.contains(&status) => ChangedMeanwhile.into(),
        Some(401) => anyhow!("the calendar server refused the username or password"),
        _ => error.into(),
    }
}

/// The status the server refused a request with, if that is what `error` is.
const fn status(error: &WebdavClientStdError) -> Option<u16> {
    if let WebdavClientStdError::Send(WebdavSendError::HttpStatus { status, .. })
    | WebdavClientStdError::WebdavFollowRedirects(WebdavFollowRedirectsError::HttpStatus {
        status,
        ..
    }) = error
    {
        Some(*status)
    } else {
        None
    }
}
