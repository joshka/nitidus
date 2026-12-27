//! The threads requests run on, each with a mail session of its own.

use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, PoisonError, RwLock};
use std::thread;
use std::time::Duration;

use super::{AccountSpec, Request, Response};
use crate::mail::MailClient;

/// How long a lane waits for a request before keeping its connection alive.
const KEEP_ALIVE_AFTER: Duration = Duration::from_secs(60);

/// Which session a request runs on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lane {
    /// Something the user is waiting to see.
    Read,

    /// A change to mail, kept in order with the others.
    Write,

    /// Something nobody is waiting for: syncing, counting, fetching ahead.
    Background,

    /// Something from the web rather than the account, which may take its time without holding up
    /// mail.
    Web,
}

/// A request's place in the order requests were sent, across lanes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Ticket(u64);

impl Ticket {
    /// The ticket after this one.
    pub fn next(self) -> Self {
        Self(self.0 + 1)
    }
}

/// A request on its way to a lane.
type Job = (Ticket, Request);

/// A response on its way back, with the ticket of the request it answers.
pub type Answer = (Ticket, Response);

/// Whose turn it is with mail kept in files. Maildir keeps a message's flags in its file name, so a
/// listing that walks the folder while a flag changes can miss the message altogether.
type Turn = Arc<RwLock<()>>;

/// The sending ends of the lanes.
pub struct Lanes {
    /// See [`Lane::Read`].
    reads: Sender<Job>,

    /// See [`Lane::Write`].
    writes: Sender<Job>,

    /// See [`Lane::Background`].
    background: Sender<Job>,

    /// See [`Lane::Web`].
    web: Sender<Job>,
}

impl Lanes {
    /// Starts every lane over `spec`, answering into `outbox`.
    pub fn open(spec: &AccountSpec, outbox: &Sender<Answer>) -> Self {
        let client = || MailClient::new(spec.accounts.clone(), spec.account.clone());
        let turn = Turn::default();
        let lane = |client| open_lane(client, Arc::clone(&turn), outbox.clone());
        Self {
            reads: lane(client().for_reading()),
            writes: lane(client()),
            background: lane(client().for_reading()),
            web: lane(client()),
        }
    }

    /// Queues a request on its lane; one sent after the lane stopped is dropped.
    pub fn send(&self, ticket: Ticket, request: Request) {
        let lane = match request.lane() {
            Lane::Read => &self.reads,
            Lane::Write => &self.writes,
            Lane::Background => &self.background,
            Lane::Web => &self.web,
        };
        let _stopped = lane.send((ticket, request));
    }
}

/// Starts one lane's thread, answering the end requests go in at.
fn open_lane(client: MailClient, turn: Turn, outbox: Sender<Answer>) -> Sender<Job> {
    let (jobs, inbox) = mpsc::channel();
    thread::spawn(move || serve(client, &turn, &inbox, &outbox));
    jobs
}

/// Answers requests until the app hangs up, keeping a connection already made alive when idle.
fn serve(mut client: MailClient, turn: &Turn, inbox: &Receiver<Job>, outbox: &Sender<Answer>) {
    let mut connected = false;
    loop {
        let carry_on = match inbox.recv_timeout(KEEP_ALIVE_AFTER) {
            Ok((ticket, request)) => {
                connected = true;
                let response = run_in_turn(request, &mut client, turn);
                outbox.send((ticket, response)).is_ok()
            }
            Err(RecvTimeoutError::Timeout) if connected => keep_alive(&mut client),
            Err(RecvTimeoutError::Timeout) => true,
            Err(RecvTimeoutError::Disconnected) => false,
        };
        if !carry_on {
            return;
        }
    }
}

/// Runs `request`. Where mail is kept in files, one that rewrites them runs alone.
fn run_in_turn(request: Request, client: &mut MailClient, turn: &Turn) -> Response {
    if request.lane() == Lane::Web || !client.keeps_files() {
        return request.run(client);
    }
    if request.rewrites() {
        let _alone = turn.write().unwrap_or_else(PoisonError::into_inner);
        request.run(client)
    } else {
        let _with_others = turn.read().unwrap_or_else(PoisonError::into_inner);
        request.run(client)
    }
}

/// Keeps an idle connection alive; a failure only means the next command reconnects, so the
/// lane carries on either way.
fn keep_alive(client: &mut MailClient) -> bool {
    let _reconnects_next_time = client.keep_alive();
    true
}
