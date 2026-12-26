//! Opening the selected message: from the copy kept when there is one, else from the backend, with
//! the next few fetched ahead.
//!
//! Holding `j` moves faster than any server answers, so only one read is ever on its way; when it
//! arrives, the message selected by then is read next and those passed by are never asked for.

use std::time::Instant;

use super::{App, Awaiting};
use crate::mail::{Envelope, FlagChange, Keyword, Message, MessageRef, Selection};
use crate::model::Change;
use crate::ui::reader::Turn;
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

    /// Whether whole conversations are shown.
    whole: bool,

    /// The conversation of the message shown, each message with its mailbox.
    conversation: Vec<(String, Envelope)>,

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
        self.opening.conversation.clear();
        self.gather_conversation();
        self.opening.shown_at = Some(Instant::now());
        self.mark_seen_when_due();
    }

    /// Finds the conversation of the message shown again, as more of it may have been listed since.
    pub(super) fn gather_conversation(&mut self) {
        let Some(envelope) = self.list.current() else {
            return;
        };
        let conversation = self.boxes.conversation(&self.mailbox(), envelope);
        if conversation != self.opening.conversation {
            self.opening.conversation = conversation;
            self.show_conversation();
        }
    }

    /// Shows whole conversations, or messages alone.
    pub(super) fn toggle_conversation(&mut self) {
        self.opening.whole = !self.opening.whole;
        if self.opening.whole && self.opening.conversation.len() < 2 {
            self.info("The only message here; others will show their whole conversation");
        }
        self.show_conversation();
    }

    /// Shows the conversation of the message shown, when whole ones are wanted, and fetches what is
    /// missing of it.
    fn show_conversation(&mut self) {
        if self.reader.message().is_none() {
            return;
        }
        let messages = self.opening.conversation.clone();
        let size = messages.len();
        if !self.opening.whole || size < 2 {
            self.reader.show_conversation(size, Vec::new());
            return;
        }
        let turns = messages
            .into_iter()
            .map(|(mailbox, envelope)| self.turn(mailbox, &envelope))
            .collect();
        self.reader.show_conversation(size, turns);
    }

    /// One message of the conversation shown, fetched when it is missing.
    fn turn(&mut self, mailbox: String, envelope: &Envelope) -> Turn {
        let reference = MessageRef {
            mailbox,
            id: envelope.id.clone(),
        };
        let selected = self.opening.target.as_ref() == Some(&reference);
        let message = self.boxes.message(envelope);
        if message.is_none() {
            self.fetch(reference, envelope);
        }
        Turn {
            sender: envelope.sender().to_owned(),
            message,
            selected,
        }
    }

    /// Marks the message shown as read, once it has been up long enough. Results
    /// passing by under a search being typed don't count.
    pub(super) fn mark_seen_when_due(&mut self) {
        let wait = self.settings.read.seen_after();
        let due = self
            .opening
            .shown_at
            .is_some_and(|shown| shown.elapsed() >= wait);
        if !due || self.overlay.is_some() {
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
        if update.selection.mailbox == self.mailbox() {
            self.list
                .edit(&ids, |envelope| envelope.apply(keyword, change));
        }
        self.recount();
        let ticket = self.track("Updating", Request::Flag(update));
        self.awaiting.insert(ticket, Awaiting::Flag(effect));
    }

    /// Fetches the messages after the selected one, so moving on is instant.
    fn fetch_ahead(&mut self) {
        let coming = self.list.coming_up(self.settings.read.fetch_ahead).to_vec();
        for envelope in coming {
            self.fetch(self.reference(&envelope), &envelope);
        }
    }

    /// Fetches a message in the background, unless it is here or on its way.
    fn fetch(&mut self, message: MessageRef, envelope: &Envelope) {
        if self.opening.ahead.contains(&message) || !self.boxes.lacks_message(envelope) {
            return;
        }
        self.opening.ahead.push(message.clone());
        let ticket = self.track("Fetching ahead", Request::Fetch(message.clone()));
        self.awaiting.insert(ticket, Awaiting::Ahead(message));
    }

    /// A fetch ahead was answered, with the message unless it failed.
    pub(super) fn fetched_ahead(&mut self, asked: &MessageRef, message: Option<&Message>) {
        self.opening.ahead.retain(|ahead| ahead != asked);
        if let Some(message) = message {
            self.boxes.keep_message(message);
            let mut conversation = self.opening.conversation.iter();
            if conversation
                .any(|(mailbox, envelope)| *mailbox == asked.mailbox && envelope.id == asked.id)
            {
                self.show_conversation();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{app, settings, settle, spec};
    use super::*;
    use crate::worker::AccountSpec;

    /// The app on the demo's work account in `dir`, with the last message of a conversation shown.
    fn work_app(dir: &std::path::Path) -> App {
        let account = AccountSpec {
            account: Some("work".into()),
            ..spec(dir.join("config.toml"))
        };
        let mut app = App::new(&account, settings(), None);
        settle(&mut app);
        let last = app
            .list
            .id_of("launch-3@nitidus.test")
            .expect("the message");
        app.list.select(&last);
        app.open_current();
        settle(&mut app);
        app
    }

    #[test]
    fn a_conversation_has_the_answers_from_sent_on_the_first_run_and_the_next() {
        let (dir, personal) = app();
        drop(personal);

        let first = work_app(dir.path()).opening.conversation.len();
        let mut again = work_app(dir.path());
        again.toggle_conversation();

        assert_eq!((first, again.opening.conversation.len()), (4, 4));
        let sent = &again.opening.conversation[1].0;
        assert!(sent.contains("Sent"), "{sent}");
    }

    #[test]
    fn a_conversation_grows_when_more_of_it_is_listed() {
        let (dir, personal) = app();
        drop(personal);
        let mut app = work_app(dir.path());
        app.opening.conversation.truncate(1);

        app.refresh();
        settle(&mut app);

        assert_eq!(app.opening.conversation.len(), 4);
    }
}
