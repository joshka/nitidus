//! Threads owning the mail sessions, so the screen never waits on the backend.
//!
//! The app sends [`Request`]s and folds the [`Response`]s back in as they arrive. Each [`Lane`] is
//! a thread with a session of its own: opening a message never waits for a mailbox being synced,
//! and writes stay in the order they were asked for. A lane connects only once it is used.
//!
//! Answers from different lanes arrive in any order, so every request gets a [`Ticket`] and its
//! answer comes back with it.

mod lanes;
mod leftovers;
mod pictures;
mod request;
mod response;
mod watch;

use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender};

use self::lanes::{Answer, Lanes};
pub use self::lanes::{Lane, Ticket};
pub use self::leftovers::{Cleared, clear};
pub use self::pictures::Arrived;
pub use self::request::{
    AfterDownload, BringBack, Download, Listing, ListingPurpose, MailboxRename, Opening, Request,
};
pub use self::response::{Failure, Response, Write};
use self::watch::Watch;
pub use crate::mail::Reach;
use crate::mail::{Accounts, MailClient};

/// The app's end of the worker threads.
pub struct Worker {
    /// Where requests go in.
    lanes: Lanes,

    /// What says when mail arrives.
    watch: Watch,

    /// Where the lanes put their answers.
    outbox: Sender<Answer>,

    /// Answers from every lane.
    answers: Receiver<Answer>,

    /// The last ticket given out.
    last: Ticket,
}

/// Which account the worker's sessions open.
#[derive(Clone)]
pub struct AccountSpec {
    /// Where the accounts are written.
    pub accounts: Accounts,

    /// The account name; the default account when `None`.
    pub account: Option<String>,

    /// Where the local copy of the mail is kept, in memory alone when `None`.
    pub database: Option<PathBuf>,
}

impl AccountSpec {
    /// This spec with the default account's name when it names none. The local copy is kept by
    /// account name, and which account is the default can change.
    pub fn named(self) -> Self {
        let find = || MailClient::new(self.accounts.clone(), None).default_account();
        let account = self.account.clone().or_else(find);
        Self { account, ..self }
    }
}

impl Worker {
    /// Starts the lanes over `spec`.
    pub fn spawn(spec: &AccountSpec) -> Self {
        let (outbox, answers) = mpsc::channel();
        Self {
            lanes: Lanes::open(spec, &outbox),
            watch: Watch::start(spec, outbox.clone()),
            outbox,
            answers,
            last: Ticket::default(),
        }
    }

    /// Goes on over new lanes, for an account that is written differently now. What was already
    /// asked for is still done and answered as the account was before.
    pub fn reopen(&mut self, spec: &AccountSpec) {
        self.lanes = Lanes::open(spec, &self.outbox);
        self.watch = Watch::start(spec, self.outbox.clone());
    }

    /// Queues a request, answering the ticket its answer will carry.
    pub fn send(&mut self, request: Request) -> Ticket {
        self.last = self.last.next();
        self.lanes.send(self.last, request);
        self.last
    }

    /// The next answer, if one has arrived.
    pub fn try_recv(&self) -> Option<Answer> {
        self.answers.try_recv().ok()
    }
}

#[cfg(test)]
mod tests {
    use std::thread;
    use std::time::{Duration, Instant};

    use super::*;
    use crate::demo::{Demo, Store};

    /// The first answer within a few seconds.
    fn next(worker: &Worker) -> Option<Answer> {
        let deadline = Instant::now() + Duration::from_secs(10);
        while Instant::now() < deadline {
            if let Some(answer) = worker.try_recv() {
                return Some(answer);
            }
            thread::sleep(Duration::from_millis(10));
        }
        None
    }

    #[test]
    fn a_request_is_answered_with_its_ticket() {
        let demo = Demo::create(None, Store::Maildir).expect("the demo");
        let mut worker = Worker::spawn(&demo.account(None));

        let asked = worker.send(Request::Accounts);

        let Some((ticket, Response::Accounts(names))) = next(&worker) else {
            panic!("the accounts")
        };
        assert_eq!((ticket, names), (asked, vec!["demo".into(), "work".into()]));
    }

    #[test]
    fn a_failure_keeps_every_cause() {
        let mut worker = Worker::spawn(&AccountSpec {
            accounts: Accounts::Files(vec!["/nonexistent/config.toml".into()]),
            account: None,
            database: None,
        });

        worker.send(Request::Mailboxes);

        let Some((_, Response::Failed(failure))) = next(&worker) else {
            panic!("a failure")
        };
        assert_eq!(failure.action, "list mailboxes");
        assert!(
            failure.error.contains("/nonexistent/config.toml"),
            "{}",
            failure.error
        );
    }
}
