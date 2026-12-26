//! Reading ahead of losing the connection: the newest messages of each mailbox are fetched while
//! nothing else is going on, so they can be read and answered offline.
//!
//! Only one thing is asked for at a time, and only when nothing is on its way, so the check for new
//! mail and whatever the user does next never wait behind more than one message.

use std::collections::{HashSet, VecDeque};

use super::connection::Connection;
use super::{App, Awaiting};
use crate::mail::{Envelope, MessageRef, PageQuery, Role};
use crate::worker::{Listing, ListingPurpose, Request};

/// The most messages fetched for this, over all mailboxes. The database keeps twice as many, so
/// messages opened by hand and these don't push each other out in turns.
pub const MOST: usize = 2500;

/// Bytes past which a message isn't fetched unasked: it is mostly attachments.
const BIG: u64 = 5_000_000;

/// What is still to be fetched.
#[derive(Default)]
pub struct Stock {
    /// Mailboxes to look at first, in the sidebar's order.
    mailboxes: VecDeque<String>,

    /// Messages to fetch, newest first within a mailbox.
    messages: VecDeque<(MessageRef, Envelope)>,

    /// Whether what is missing has to be worked out again.
    stale: bool,
}

impl App {
    /// Starts over: looks at every mailbox worth reading offline, then fetches what it lacks.
    pub(super) fn restock(&mut self) {
        self.stock.stale = true;
        self.stock.mailboxes = self.worth_keeping().into();
    }

    /// Fetches what newly `arrived` mail adds.
    pub(super) fn stock_arrivals(&mut self, arrived: &[Envelope]) {
        self.stock.stale |= !arrived.is_empty();
    }

    /// The mailboxes to read offline and to search together: all but junk and trash.
    pub(super) fn worth_keeping(&self) -> Vec<String> {
        let mailboxes = self.sidebar.mailboxes().iter();
        mailboxes
            .filter(|mailbox| !matches!(mailbox.role(), Role::Junk | Role::Trash))
            .map(|mailbox| mailbox.id.clone())
            .collect()
    }

    /// Asks for the next thing, when there is a connection with nothing on its way.
    pub(super) fn stock_when_idle(&mut self) {
        let idle = self.connection == Connection::Up && self.pending.is_empty();
        if !idle || self.settings.sync.keep == 0 {
            return;
        }
        if let Some(mailbox) = self.stock.mailboxes.pop_front() {
            self.look_at(mailbox);
            return;
        }
        if std::mem::take(&mut self.stock.stale) {
            self.stock.messages = self.missing().into();
        }
        if let Some((message, envelope)) = self.stock.messages.pop_front() {
            self.fetch(message, &envelope);
        }
    }

    /// Lists the first page of `mailbox`.
    pub(super) fn look_at(&mut self, mailbox: String) {
        self.boxes.load(&mailbox);
        let listing = Listing {
            query: PageQuery::first(mailbox, None),
            purpose: ListingPurpose::Stock,
        };
        let ticket = self.track("Looking ahead", Request::Envelopes(listing.clone()));
        self.awaiting.insert(ticket, Awaiting::Listing(listing));
    }

    /// The newest messages of each mailbox that aren't kept yet.
    fn missing(&mut self) -> Vec<(MessageRef, Envelope)> {
        let kept = self.boxes.store.kept_messages();
        let Some(kept) = self.boxes.settle(kept) else {
            return Vec::new();
        };
        let mut wanted = Vec::new();
        for mailbox in self.worth_keeping() {
            let newest = self.boxes.newest(&mailbox, self.settings.sync.keep);
            wanted.extend(newest.iter().cloned().map(|envelope| {
                let mailbox = mailbox.clone();
                let id = envelope.id.clone();
                (MessageRef { mailbox, id }, envelope)
            }));
        }
        wanted.truncate(MOST);
        wanted.retain(|(_, envelope)| is_missing(envelope, &kept));
        wanted
    }
}

/// Whether `envelope`'s message can be kept and isn't among those `kept`.
fn is_missing(envelope: &Envelope, kept: &HashSet<String>) -> bool {
    let small = envelope.size.is_none_or(|size| size <= BIG);
    let id = envelope.message_id.as_ref();
    small && id.is_some_and(|id| !kept.contains(id))
}

#[cfg(test)]
mod tests {
    use tempfile::TempDir;

    use super::super::tests::{app, press, settle, spec};
    use super::*;
    use crate::settings::Settings;

    /// Lets the app fetch until it has nothing left to ask for.
    fn stock(app: &mut App) {
        app.restock();
        loop {
            app.stock_when_idle();
            if app.pending.is_empty() {
                return;
            }
            settle(app);
        }
    }

    /// The demo keeping `keep` messages of each mailbox.
    fn stocked(keep: usize) -> (TempDir, App) {
        let (dir, app) = app();
        drop(app);
        let settings: Settings = toml::from_str(&format!("sync.keep = {keep}")).expect("settings");
        let mut app = App::new(&spec(dir.path().join("config.toml")), settings, None);
        settle(&mut app);
        stock(&mut app);
        (dir, app)
    }

    #[test]
    fn a_mailbox_never_opened_can_be_read_offline() {
        let (_dir, mut app) = stocked(5);
        app.disconnected();

        app.sidebar.select_named("Archive");
        app.open_mailbox();

        let shown = app
            .reader
            .message()
            .and_then(|message| message.text.clone());
        assert!(app.list.len() > 0 && shown.is_some());
    }

    #[test]
    fn what_a_message_says_is_found_offline() {
        let (_dir, mut app) = stocked(20);
        app.disconnected();

        app.search_for("\"ridge trail\"".into());

        let found = app.list.current().and_then(|found| found.subject.clone());
        assert_eq!(
            (app.list.len(), found.as_deref()),
            (1, Some("Weekend hike?"))
        );
    }

    #[test]
    fn only_as_many_as_asked_for_are_fetched() {
        let (_dir, app) = stocked(5);
        let inbox = app.mailbox();
        let kept = app.boxes.store.kept_messages().expect("the kept messages");

        let newest = app.boxes.newest(&inbox, 12);

        let missing = newest.iter().map(|envelope| is_missing(envelope, &kept));
        assert_eq!(missing.filter(|missing| *missing).count(), 7);
    }

    #[test]
    fn nothing_is_fetched_offline_or_while_something_is_on_its_way() {
        let (_dir, mut app) = stocked(0);
        app.settings.sync.keep = 5;
        app.restock();

        app.disconnected();
        app.stock_when_idle();
        let offline = app.pending.len();
        press(&mut app, "");
        app.refresh();
        let refreshing = app.pending.len();
        app.stock_when_idle();

        assert_eq!((offline, app.pending.len()), (0, refreshing));
    }

    #[test]
    fn a_message_that_is_mostly_attachments_is_left() {
        let mut envelope = crate::mail::fixtures::envelope("1", "Ada", "Photos", 1, &[]);
        envelope.message_id = Some("photos@x.test".into());
        let small = is_missing(&envelope, &HashSet::new());

        envelope.size = Some(BIG + 1);

        assert!(small && !is_missing(&envelope, &HashSet::new()));
    }
}
