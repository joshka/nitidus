//! Hearing of changes as they happen, over JMAP's event source (RFC 8620 section 7.3): one long
//! answer to which the server adds a line whenever something changes.

use std::io::{self, ErrorKind};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};

use anyhow::{Context as _, Result};
use himalaya::unified::backend::Backend;
use io_jmap::client::{JmapClientStd, JmapClientStdError};
use io_jmap::coroutine::{JmapCoroutine, JmapCoroutineState, JmapYield};
use io_jmap::rfc8620::event_source::JmapCloseAfter;
use io_jmap::rfc8620::event_source::subscribe::{
    JmapEventSource, JmapEventSourceError, JmapEventSourceOptions, JmapEventSourceYield,
};

use super::MailClient;

/// How often the server is asked to say something, in seconds, so a dead connection shows.
const PING_EVERY: u64 = 60;

/// How long the server may stay silent before the connection counts as dead.
const SILENT_FOR: Duration = Duration::from_secs(200);

/// What listening for a while came to.
enum Heard {
    /// Something changed.
    Change,

    /// The server said something else, which at least shows it is still there. The event source
    /// passes over pings, so they come here as a read that led to nothing.
    Ping,

    /// The server ended the answer.
    End,
}

/// The event source as a coroutine [`JmapClientStd::run`] takes, complete at each thing the
/// server says. It is borrowed, so listening can go on after that or a read that timed out.
struct Listening<'a> {
    /// The event source.
    source: &'a mut JmapEventSource,

    /// When the server last said anything.
    heard_at: &'a mut Instant,
}

impl JmapCoroutine for Listening<'_> {
    type Yield = JmapYield;
    type Return = Result<Heard, io::Error>;

    fn resume(&mut self, read: Option<&[u8]>) -> JmapCoroutineState<Self::Yield, Self::Return> {
        if read.is_some() {
            *self.heard_at = Instant::now();
        }
        let step = self.source.resume(read);
        let asks_for_more = matches!(
            step,
            JmapCoroutineState::Yielded(JmapEventSourceYield::WantsRead)
        );
        if read.is_some() && asks_for_more {
            return JmapCoroutineState::Complete(Ok(Heard::Ping));
        }
        passed_on(step)
    }
}

/// One step of the event source as one of [`Listening`].
fn passed_on(
    step: JmapCoroutineState<JmapEventSourceYield, Result<(), JmapEventSourceError>>,
) -> JmapCoroutineState<JmapYield, Result<Heard, io::Error>> {
    match step {
        JmapCoroutineState::Yielded(JmapEventSourceYield::WantsRead) => {
            JmapCoroutineState::Yielded(JmapYield::WantsRead)
        }
        JmapCoroutineState::Yielded(JmapEventSourceYield::WantsWrite(bytes)) => {
            JmapCoroutineState::Yielded(JmapYield::WantsWrite(bytes))
        }
        JmapCoroutineState::Yielded(JmapEventSourceYield::Frame { .. }) => {
            JmapCoroutineState::Complete(Ok(Heard::Change))
        }
        JmapCoroutineState::Complete(Ok(())) => JmapCoroutineState::Complete(Ok(Heard::End)),
        JmapCoroutineState::Complete(Err(error)) => {
            JmapCoroutineState::Complete(Err(io::Error::other(error)))
        }
    }
}

impl MailClient {
    /// Whether the account's server can say when something changes.
    pub fn hears_changes(&self) -> bool {
        matches!(self.storage(), Ok(Some(Backend::Jmap)))
    }

    /// Opens the session of a JMAP account, which any command of the protocol's own does.
    pub(super) fn open_jmap(&mut self) -> Result<()> {
        self.run(["jmap", "mailbox", "query"]).map(drop)
    }

    /// Listens for changes to mail until `carry_on` says no, asking it whenever the server says
    /// something, which is once a minute at least. Fails when the connection does.
    pub fn listen(&mut self, mut carry_on: impl FnMut(Change) -> bool) -> Result<()> {
        self.open_jmap()?;
        let (_, client) = self.session.jmap.as_mut().context("no JMAP session")?;
        let session = client.session().context("no JMAP session")?;
        let url = session.api_url.join(&session.event_source_url)?;
        let mut source = JmapEventSource::new(
            session,
            client.http_auth(),
            &["Email"],
            PING_EVERY,
            JmapCloseAfter::No,
            Arc::new(AtomicBool::new(false)),
            JmapEventSourceOptions::default(),
        )?;
        client.auxiliary(&url, |client| follow(client, &mut source, &mut carry_on))
    }
}

/// What [`MailClient::listen`] asks about going on with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change {
    /// Mail changed.
    Mail,

    /// Nothing did for a moment.
    Nothing,
}

/// Follows `source` over the connection of `client`.
fn follow(
    client: &mut JmapClientStd,
    source: &mut JmapEventSource,
    carry_on: &mut impl FnMut(Change) -> bool,
) -> Result<(), JmapClientStdError> {
    let mut heard_at = Instant::now();
    loop {
        let listening = Listening {
            source,
            heard_at: &mut heard_at,
        };
        let change = match client.run(listening) {
            Ok(Heard::Change) => Change::Mail,
            Ok(Heard::Ping) => Change::Nothing,
            Ok(Heard::End) => return Err(io::Error::from(ErrorKind::UnexpectedEof).into()),
            Err(JmapClientStdError::Io(error)) if is_a_pause(&error) => Change::Nothing,
            Err(error) => return Err(error),
        };
        if !carry_on(change) {
            return Ok(());
        }
        if heard_at.elapsed() > SILENT_FOR {
            return Err(io::Error::from(ErrorKind::TimedOut).into());
        }
    }
}

/// Whether a read only gave up waiting.
fn is_a_pause(error: &io::Error) -> bool {
    matches!(error.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut)
}
