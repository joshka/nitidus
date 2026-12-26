//! The thread that hears of new mail as it arrives, where the server can say so.
//!
//! It only says that something changed; the app then checks as it does every so often anyway, so a
//! server that says nothing, or a connection lost unnoticed, costs a delay and nothing else.

use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender, TryRecvError};
use std::thread;
use std::time::{Duration, Instant};

use super::lanes::{Answer, Ticket};
use super::{AccountSpec, Response};
use crate::mail::{Change, MailClient};

/// How long to leave the connections the screen waits for to themselves at the start.
const START_AFTER: Duration = Duration::from_secs(3);

/// The first wait before listening again after a failure; each further one is twice as long.
const RETRY_AFTER: Duration = Duration::from_secs(5);

/// The longest wait before listening again.
const RETRY_AT_MOST: Duration = Duration::from_mins(5);

/// How long a connection has to have lasted for its loss not to count as another failure in a row.
const LASTED: Duration = Duration::from_mins(2);

/// Ends the thread when dropped, the next time its server says something.
pub struct Watch(#[expect(dead_code, reason = "held for its drop")] Sender<()>);

impl Watch {
    /// Starts listening on `spec`'s account, telling `outbox` of each change.
    pub fn start(spec: &AccountSpec, outbox: Sender<Answer>) -> Self {
        let client = MailClient::new(spec.accounts.clone(), spec.account.clone()).for_reading();
        let (held, dropped) = mpsc::channel();
        thread::spawn(move || watch(client, &dropped, &outbox));
        Self(held)
    }
}

/// Listens until the app lets go, starting again when the connection fails.
fn watch(mut client: MailClient, dropped: &Receiver<()>, outbox: &Sender<Answer>) {
    let mut wait = START_AFTER;
    let mut retry = RETRY_AFTER;
    while client.hears_changes() && dropped.recv_timeout(wait) == Err(RecvTimeoutError::Timeout) {
        let started = Instant::now();
        let listened = client.listen(|change| {
            let told = change == Change::Nothing
                || outbox
                    .send((Ticket::default(), Response::MailChanged))
                    .is_ok();
            told && dropped.try_recv() == Err(TryRecvError::Empty)
        });
        if listened.is_ok() {
            return;
        }
        client.hang_up();
        if started.elapsed() > LASTED {
            retry = RETRY_AFTER;
        }
        wait = retry;
        retry = (retry * 2).min(RETRY_AT_MOST);
    }
}
