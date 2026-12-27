//! The thread that waits for the calendar server, so the screen never does. Requests are done one
//! at a time in the order they were asked for, so a listing shows the write before it.

use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;

use anyhow::Result;
use jiff::Timestamp;

use super::{
    Agenda, CalendarAccount, ChangedMeanwhile, Event, Plan, Server, Task, Todo, Window, list,
    server,
};
use crate::mail::Reach;

/// Something to ask the server for.
pub enum Errand {
    /// Everything around now.
    List,

    /// A change.
    Write(Write),
}

/// A change to the calendars.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Write {
    /// A new event in the calendar with this id.
    Create(String, Plan),

    /// An event made what the plan says.
    Change(Box<Event>, Plan),

    /// An event deleted.
    Delete(Box<Event>),

    /// A new task in the calendar with this id.
    CreateTask(String, Todo),

    /// A task made what the plan says.
    ChangeTask(Box<Task>, Todo),

    /// A task deleted.
    DeleteTask(Box<Task>),

    /// A task marked done, or to be done again if it was done.
    Tick(Box<Task>),
}

/// What the server said.
pub enum Answer {
    /// Everything around now.
    Listed(Agenda),

    /// The listing failed for this reason.
    NotListed(String),

    /// The write was done.
    Wrote(Write),

    /// The write failed for this reason.
    NotWritten(Write, Refused),
}

/// Why a write wasn't done.
pub enum Refused {
    /// The event or task is not the one it was made from any more.
    Changed,

    /// Something else, and how far the write got.
    Failed(String, Reach),
}

/// The app's end of the thread.
pub struct Worker {
    /// Where errands go in.
    errands: Sender<Errand>,

    /// Where answers come out.
    answers: Receiver<Answer>,
}

impl Worker {
    /// Starts the thread over `account`. It connects once there is something to ask.
    pub fn start(account: &CalendarAccount) -> Self {
        let (errands, inbox) = mpsc::channel();
        let (outbox, answers) = mpsc::channel();
        let account = account.clone();
        thread::spawn(move || {
            let mut server = server(&account);
            for errand in inbox {
                if outbox.send(run(server.as_mut(), errand)).is_err() {
                    return;
                }
            }
        });
        Self { errands, answers }
    }

    /// Asks for `errand`.
    pub fn send(&self, errand: Errand) {
        let _stopped = self.errands.send(errand);
    }

    /// The next answer, if one has arrived.
    pub fn try_recv(&self) -> Option<Answer> {
        self.answers.try_recv().ok()
    }
}

/// Does `errand` over `server`.
fn run(server: &mut dyn Server, errand: Errand) -> Answer {
    match errand {
        Errand::List => match list(server, Window::around(Timestamp::now())) {
            Ok(agenda) => Answer::Listed(agenda),
            Err(error) => Answer::NotListed(format!("{error:#}")),
        },
        Errand::Write(write) => match perform(server, &write) {
            Ok(()) => Answer::Wrote(write),
            Err(error) => Answer::NotWritten(write, refused(&error)),
        },
    }
}

/// Does `write` over `server`.
fn perform(server: &mut dyn Server, write: &Write) -> Result<()> {
    match write {
        Write::Create(calendar, plan) => server.create(calendar, plan),
        Write::Change(event, plan) => server.change(event, plan),
        Write::Delete(event) => server.delete(event),
        Write::CreateTask(calendar, todo) => server.create_task(calendar, todo),
        Write::ChangeTask(task, todo) => server.change_task(task, todo),
        Write::DeleteTask(task) => server.delete_task(task),
        Write::Tick(task) => server.tick(task),
    }
}

/// What `error` means for the write that met it.
fn refused(error: &anyhow::Error) -> Refused {
    if error.is::<ChangedMeanwhile>() {
        Refused::Changed
    } else {
        Refused::Failed(format!("{error:#}"), Reach::of(error))
    }
}
