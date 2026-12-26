//! Opening the selected message: from the copy kept when there is one, else from the backend, with
//! the next few fetched ahead.
//!
//! Holding `j` moves faster than any server answers, so only one read is ever on its way; when it
//! arrives, the message selected by then is read next and those passed by are never asked for.

use std::time::Instant;

use super::{App, Awaiting};
use crate::mail::{Envelope, FlagChange, Keyword, Message, MessageRef, Selection};
use crate::model::Change;
use crate::worker::{FlagUpdate, Request};

/// Where opening the selected message has got.
#[derive(Default)]
pub struct Opening {
    /// The message the reader shows or waits for.
    target: Option<MessageRef>,

    /// Whether a read is on its way.
    reading: bool,

    /// When the message was shown, until it counts as read.
    shown_at: Option<Instant>,

    /// Messages being fetched ahead.
    ahead: Vec<MessageRef>,
}

impl App {
    /// Shows the selected message, or clears the reader when nothing is selected.
    pub(super) fn open_current(&mut self) {
        let Some(envelope) = self.list.current().cloned() else {
            self.close_message();
            return;
        };
        let target = Some(self.reference(&envelope));
        if self.opening.target == target {
            return;
        }
        self.opening.target = target;
        self.opening.shown_at = None;
        self.reader.wait();
        match self.boxes.message(&envelope) {
            Some(message) => self.show_message(message),
            None => self.read_target(),
        }
        self.fetch_ahead();
        self.find_more_if_near_end();
    }

    /// Empties the reader.
    pub(super) fn close_message(&mut self) {
        self.opening.target = None;
        self.opening.shown_at = None;
        self.reader.clear();
    }

    /// How the backend knows a message of the open mailbox.
    fn reference(&self, envelope: &Envelope) -> MessageRef {
        MessageRef {
            mailbox: self.mailbox(),
            id: envelope.id.clone(),
        }
    }

    /// Asks for the message the reader waits for, unless a read is already on its way.
    fn read_target(&mut self) {
        let waiting = self.reader.loading && !self.opening.reading;
        let Some(target) = self.opening.target.clone().filter(|_| waiting) else {
            return;
        };
        self.opening.reading = true;
        let ticket = self.track("Reading", Request::Read(target.clone()));
        self.awaiting.insert(ticket, Awaiting::Read(target));
    }

    /// A message was read: keep it, show it if it is still the selected one, else read that.
    pub(super) fn message_read(&mut self, asked: &MessageRef, message: Message) {
        self.opening.reading = false;
        self.boxes.keep_message(&message);
        if self.opening.target.as_ref() == Some(asked) && self.reader.loading {
            self.show_message(message);
        } else {
            self.read_target();
        }
    }

    /// A read failed; the message selected meanwhile is read next.
    pub(super) fn read_failed(&mut self, asked: &MessageRef) {
        self.opening.reading = false;
        if self.opening.target.as_ref() == Some(asked) {
            self.reader.loading = false;
        } else {
            self.read_target();
        }
    }

    /// Shows `message` and starts counting towards it being read.
    fn show_message(&mut self, message: Message) {
        self.reader.show(message);
        self.opening.shown_at = Some(Instant::now());
        self.mark_seen_when_due();
    }

    /// Marks the message shown as read, once it has been up long enough.
    pub(super) fn mark_seen_when_due(&mut self) {
        let wait = self.settings.read.seen_after();
        let due = self
            .opening
            .shown_at
            .is_some_and(|shown| shown.elapsed() >= wait);
        if !due {
            return;
        }
        self.opening.shown_at = None;
        let unread = |envelope: &&Envelope| !envelope.has(Keyword::Seen);
        if let Some(envelope) = self.list.current().filter(unread) {
            let selection = Selection {
                mailbox: self.mailbox(),
                ids: vec![envelope.id.clone()],
            };
            self.send_flag(FlagUpdate {
                selection,
                keyword: Keyword::Seen,
                change: FlagChange::Add,
            });
        }
    }

    /// Leaves the message shown as it is, as when the user just said whether it is read.
    pub(super) fn leave_seen_alone(&mut self) {
        self.opening.shown_at = None;
    }

    /// Changes a flag in the list at once, and in the backend.
    pub(super) fn send_flag(&mut self, update: FlagUpdate) {
        let Selection { mailbox, ids } = update.selection.clone();
        let (keyword, change) = (update.keyword, update.change);
        let effect = self
            .boxes
            .change(mailbox, ids.clone(), Change::Flag(keyword, change));
        self.list
            .edit(&ids, |envelope| envelope.apply(keyword, change));
        self.recount();
        let ticket = self.track("Updating", Request::Flag(update));
        self.awaiting.insert(ticket, Awaiting::Flag(effect));
    }

    /// Fetches the messages after the selected one, so moving on is instant.
    fn fetch_ahead(&mut self) {
        let coming = self.list.coming_up(self.settings.read.fetch_ahead).to_vec();
        for envelope in coming {
            let message = self.reference(&envelope);
            if self.opening.ahead.contains(&message) || !self.boxes.lacks_message(&envelope) {
                continue;
            }
            self.opening.ahead.push(message.clone());
            let ticket = self.track("Fetching ahead", Request::Fetch(message.clone()));
            self.awaiting.insert(ticket, Awaiting::Ahead(message));
        }
    }

    /// A fetch ahead was answered, with the message unless it failed.
    pub(super) fn fetched_ahead(&mut self, asked: &MessageRef, message: Option<&Message>) {
        self.opening.ahead.retain(|ahead| ahead != asked);
        if let Some(message) = message {
            self.boxes.keep_message(message);
        }
    }
}
