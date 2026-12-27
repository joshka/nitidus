//! Whether the backend can be reached, and what waits until it can.
//!
//! Writes wait until the backend has answered something in this run: one sent into a dead
//! connection may or may not arrive, and holding it is the only way to be sure of a draft. The
//! usual check for new mail finds out when the connection is back.

use jiff::Timestamp;

use super::App;
use super::triage::plural;
pub use crate::ui::sidebar::Connection;
use crate::worker::{Failure, Reach, Request, Response};

/// What goes through another server than the open account's mailboxes.
const ELSEWHERE: [&str; 2] = ["send", "send from other accounts"];

impl App {
    /// Notes what a response says of the connection.
    #[expect(clippy::too_many_lines, reason = "one line per response")]
    pub(super) fn hear(&mut self, response: &Response) {
        match response {
            Response::Mailboxes(_) => {
                let _relisted_already = self.connected();
            }
            Response::Counts(_)
            | Response::Envelopes(_)
            | Response::Labels(_)
            | Response::Message(_)
            | Response::Source(..)
            | Response::Wrote(..)
            | Response::BroughtBack(..)
            | Response::HeldMail(_)
            | Response::Released(_)
            | Response::Finished => {
                if self.connected() {
                    self.request("Loading mailboxes", Request::Mailboxes);
                }
            }
            Response::Failed(failure) => self.hear_failure(failure),
            Response::Accounts(_)
            | Response::Contacts(_)
            | Response::Masks(_)
            | Response::MaskedAddresses(_)
            | Response::MaskedMade(_)
            | Response::MaskedSet(..)
            | Response::Held(_)
            | Response::Cleared(_)
            | Response::MailChanged
            | Response::MailboxesChanged(_)
            | Response::Template(_)
            | Response::Submitted(..)
            | Response::Pictures(..)
            | Response::RemotePictures(..)
            | Response::Downloaded(..) => {}
        }
    }

    /// Notes a failure that says the connection is down. One of [`ELSEWHERE`] doesn't, as it may
    /// be that other server alone.
    fn hear_failure(&mut self, failure: &Failure) {
        if failure.reach != Reach::Refused && !ELSEWHERE.contains(&failure.action) {
            self.disconnected();
        }
    }

    /// The backend answered, so what waited can go out. Answers whether it had been down.
    fn connected(&mut self) -> bool {
        let was_down = self.connection == Connection::Down;
        self.connection = Connection::Up;
        self.sidebar.connection = Connection::Up;
        let held = self.outbox.held();
        if was_down && held > 0 {
            self.info(format!(
                "Back online · sending {held} change{}",
                plural(held)
            ));
        }
        self.send_due();
        was_down
    }

    /// The backend couldn't be reached.
    pub(super) fn disconnected(&mut self) {
        self.connection = Connection::Down;
        self.sidebar.connection = Connection::Down;
    }

    /// What to say on quitting of the changes that couldn't go out, if any. Those still waiting to
    /// be undone count, as quitting would have sent them.
    pub(super) fn left_waiting(&self) -> Option<String> {
        let held = self.outbox.waiting_until(Timestamp::now() + self.grace());
        (held > 0).then(|| {
            format!(
                "nitidus: no connection, so {held} change{} will go out next time",
                plural(held)
            )
        })
    }

    /// What the top bar says while the backend can't be reached.
    pub(super) fn standing(&self) -> Option<String> {
        let held = self.outbox.held();
        match (self.connection, held) {
            (Connection::Down, 0) => Some("Offline".to_owned()),
            (Connection::Down, _) => {
                Some(format!("Offline · {held} change{} waiting", plural(held)))
            }
            (Connection::Untried | Connection::Up, _) => None,
        }
    }
}
