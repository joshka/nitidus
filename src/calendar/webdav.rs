//! The calendars over `CalDAV`, spoken in-process through io-webdav.

use anyhow::{Context, Result, anyhow, bail};
use io_http::rfc7617::basic::HttpAuthBasic;
use io_webdav::client::{WebdavClientStd, WebdavClientStdConnectOptions, WebdavClientStdError};
use io_webdav::rfc4918::WebdavAuth;
use io_webdav::rfc4918::follow_redirects::WebdavFollowRedirectsError;
use io_webdav::rfc4918::send::WebdavSendError;
use jiff::Timestamp;
use url::Url;

use super::{Calendar, CalendarAccount, ChangedMeanwhile, Event, Plan, Server, Window, object};

/// What a calendar says it holds when it holds events.
const EVENTS: &str = "VEVENT";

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
}

impl Server for Webdav {
    fn calendars(&mut self) -> Result<Vec<Calendar>> {
        let listed = self.ask(WebdavClientStd::list_calendars)?;
        let holding_events = listed.into_iter().filter(|calendar| {
            calendar.components.is_empty() || calendar.components.contains(EVENTS)
        });
        let calendars = holding_events.map(|calendar| Calendar {
            name: calendar.display_name.unwrap_or_else(|| calendar.id.clone()),
            id: calendar.id,
        });
        Ok(calendars.collect())
    }

    fn events(&mut self, calendar: &str, window: Window) -> Result<Vec<Event>> {
        let filter = overlapping(window);
        let listed = self.ask(|client| client.list_items(calendar, &filter))?;
        if listed.truncated {
            bail!("the server listed only some of the events");
        }
        let items = listed.items.iter();
        let events = items.flat_map(|item| {
            let text = String::from_utf8_lossy(&item.data);
            let events = object::read(&text, window).into_iter();
            events.map(|event| Event {
                calendar: calendar.to_owned(),
                id: item.id.clone(),
                etag: item.etag.clone(),
                ..event
            })
        });
        Ok(events.collect())
    }

    fn create(&mut self, calendar: &str, plan: &Plan) -> Result<()> {
        let now = Timestamp::now();
        let uid = object::new_uid(now);
        let text = object::write(plan, &uid, now)?;
        let id = format!("{uid}.ics");
        self.ask(|client| client.create_item(calendar, &id, text.into_bytes()))?;
        Ok(())
    }

    fn change(&mut self, event: &Event, plan: &Plan) -> Result<()> {
        let version = version(event)?;
        let held = self.ask(|client| client.read_item(&event.calendar, &event.id))?;
        if held.etag.as_deref() != Some(version) {
            return Err(ChangedMeanwhile.into());
        }
        let text = String::from_utf8(held.data).context("the event isn't text")?;
        let changed = object::change(&text, &event.plan(), plan, Timestamp::now())?;
        self.ask(|client| {
            let changed = changed.into_bytes();
            client.update_item(&event.calendar, &event.id, changed, Some(version))
        })?;
        Ok(())
    }

    fn delete(&mut self, event: &Event) -> Result<()> {
        let version = version(event)?;
        self.ask(|client| client.delete_item(&event.calendar, &event.id, Some(version)))
    }
}

/// The version of `event` a write names. Without one, a change made elsewhere could be lost.
pub fn version(event: &Event) -> Result<&str> {
    let version = event.etag.as_deref();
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
