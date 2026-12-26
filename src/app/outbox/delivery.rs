//! Errands going to the backend: when each goes, what its answer means, and trying again.
//!
//! An errand whose connection failed waits for the next one. If the backend was never reached it
//! goes again as it was. If the connection was lost on the way it may have been done already, so
//! the messages are found again by `Message-ID` and those already gone are passed over. A draft
//! can't be found again, so it is never sent twice: it is opened or saved instead.

use jiff::{SignedDuration, Timestamp};

use super::{Attempt, Outgoing, State, Undo};
use crate::app::connection::Connection;
use crate::app::{App, Awaiting};
use crate::mail::{Draft, FlagUpdate, Receipt, Role, Selection, Submit};
use crate::model::{Change, EffectId};
use crate::store::{Entry, Errand};
use crate::ui::composer::Composer;
use crate::worker::{Reach, Request};

/// How long a draft waits before the server for outgoing mail is tried again.
const RESEND_AFTER: SignedDuration = SignedDuration::from_secs(60);

impl App {
    /// Sends the errands whose wait is over.
    pub(in crate::app) fn send_due(&mut self) {
        self.send_until(Timestamp::now());
    }

    /// Sends every errand but those scheduled for later, which stay in the journal.
    pub(in crate::app) fn send_waiting(&mut self) {
        self.send_until(Timestamp::now() + self.grace());
    }

    /// Sends the errands due by `then`, oldest first, once the backend is known to answer.
    fn send_until(&mut self, then: Timestamp) {
        if self.connection != Connection::Up {
            return;
        }
        let due: Vec<i64> = self
            .outbox
            .errands
            .iter()
            .filter(|errand| errand.state == State::Waiting && errand.due <= then)
            .map(|errand| errand.id)
            .collect();
        for id in due {
            self.send_errand(id);
        }
        self.hand_over(then);
    }

    /// Hands one errand to the backend, noting so first: once it might have been done, it must not
    /// be done again.
    pub(super) fn send_errand(&mut self, id: i64) {
        let noted = self.boxes.store.journal_sent(id);
        self.boxes.settle(noted);
        let Some(outgoing) = self.outbox.get_mut(id) else {
            return;
        };
        outgoing.state = State::Sent;
        let (doing, request) = match outgoing.attempt {
            Attempt::First => first_attempt(outgoing.errand.clone()),
            Attempt::Again => (
                "Finishing up",
                Request::Finish(Box::new(outgoing.errand.clone())),
            ),
        };
        let ticket = self.track(doing, request);
        self.awaiting.insert(ticket, Awaiting::Errand(id));
    }

    /// An errand was done: cross it out, and answer the draft it sent, if it was a send.
    pub(in crate::app) fn errand_done(&mut self, id: i64, receipt: &Receipt) -> Option<Box<Draft>> {
        let crossed_out = self.boxes.store.journal_done(id);
        self.boxes.settle(crossed_out);
        let latest = self.latest;
        let outgoing = self.outbox.get_mut(id)?;
        outgoing.state = State::Done;
        outgoing.labels.clone_from(&receipt.labels);
        let (effect, errand) = (outgoing.effect, outgoing.errand.clone());
        if let Some(effect) = effect {
            self.boxes.confirm(effect, latest, receipt);
        }
        if errand.leaving().is_none() && !matches!(errand, Errand::Send(_)) {
            // Undo never looks these up; a flag is undone by sending its opposite.
            self.outbox.errands.retain(|errand| errand.id != id);
        }
        let changed = changed_by(&errand, receipt).into_iter();
        changed.for_each(|mailbox| self.check_mailbox(mailbox));
        match errand {
            Errand::Send(draft) => return Some(draft),
            Errand::Label(labeling) => self.see_label(labeling.selection.mailbox),
            Errand::Move { .. }
            | Errand::Copy { .. }
            | Errand::Delete { .. }
            | Errand::Flag { .. }
            | Errand::Save(_) => {}
        }
        None
    }

    /// A second attempt at an errand was done.
    pub(in crate::app) fn errand_finished(&mut self, id: i64) {
        if self.errand_done(id, &Receipt::default()).is_some() {
            self.error("A message may not have been sent; it is in Drafts");
        }
        let drafts = self.sidebar.find(Role::Drafts);
        if let Some(drafts) = drafts.map(|drafts| drafts.id.clone()) {
            self.check_mailbox(drafts);
        }
        self.check_open_mailbox();
    }

    /// An errand failed, having got as far as `reach`: hold it for another try when the connection
    /// was at fault, else put things back as they were.
    pub(in crate::app) fn errand_failed(&mut self, id: i64, reach: Reach) {
        let Some(outgoing) = self.outbox.get_mut(id) else {
            return;
        };
        let sending = matches!(outgoing.errand, Errand::Send(_));
        match (reach, outgoing.attempt) {
            (Reach::Unreached, Attempt::First) => {
                outgoing.state = State::Waiting;
                let after = if sending {
                    RESEND_AFTER
                } else {
                    SignedDuration::ZERO
                };
                outgoing.due = Timestamp::now() + after;
                let held = self.boxes.store.journal_held(id);
                self.boxes.settle(held);
            }
            (Reach::Lost, Attempt::First) if sending => self.give_up(id),
            (Reach::Unreached | Reach::Lost, _) => {
                outgoing.state = State::Waiting;
                outgoing.due = Timestamp::now();
                outgoing.attempt = Attempt::Again;
            }
            (Reach::Refused, _) => self.give_up(id),
        }
    }

    /// Puts the screen back as it was before the errand, and a draft back in the composer.
    pub(super) fn give_up(&mut self, id: i64) {
        let errands = &mut self.outbox.errands;
        let Some(index) = errands.iter().position(|errand| errand.id == id) else {
            return;
        };
        let outgoing = errands.remove(index);
        if let Some(effect) = outgoing.effect {
            self.boxes.forget(effect);
            self.show_list();
        }
        if self.stays_written(id, outgoing.errand, outgoing.attempt) {
            return;
        }
        let crossed_out = self.boxes.store.journal_done(id);
        self.boxes.settle(crossed_out);
    }

    /// Opens the draft of an errand given up on again. While another draft is open it can't be, so
    /// it is saved, and one that can't be saved either stays in the journal for the next run to
    /// try. Answers whether the journal still needs the errand.
    fn stays_written(&mut self, id: i64, errand: Errand, attempt: Attempt) -> bool {
        if !matches!(errand, Errand::Send(_) | Errand::Save(_)) {
            return false;
        }
        if self.quit || self.drafting.is_open() {
            if attempt == Attempt::First {
                self.save_instead(id, errand);
            }
            return true;
        }
        let (Errand::Send(draft) | Errand::Save(draft)) = errand else {
            return false;
        };
        self.drafting.reopen(Composer::new(*draft));
        self.keep_draft();
        false
    }

    /// Saves a draft that couldn't be sent, under the number it already has.
    fn save_instead(&mut self, id: i64, errand: Errand) {
        self.outbox.errands.push(Outgoing {
            id,
            errand,
            effect: None,
            due: Timestamp::now(),
            state: State::Waiting,
            attempt: Attempt::Again,
            labels: Vec::new(),
            offer_at: None,
            held: None,
        });
        self.send_due();
    }

    /// Takes on what a run that ended early left in the journal. Its messages leave the list again
    /// at once, and it goes out when the backend answers.
    pub(in crate::app) fn take_on_left_over(&mut self) {
        let left = self.boxes.store.take_over();
        for entry in self.boxes.settle(left).unwrap_or_default() {
            self.take_on(entry);
        }
        self.show_list_if_open();
    }

    /// Takes on one entry. A draft that never went out has the usual time to be taken back; one
    /// that may have is saved, never sent again.
    fn take_on(&mut self, entry: Entry) {
        let soonest = Timestamp::now() + self.grace();
        let fresh_draft = matches!(entry.errand, Errand::Send(_)) && !entry.sent;
        if fresh_draft {
            self.outbox.remember(Undo::Errand(entry.id));
            if entry.due <= soonest {
                self.info("Sending a message left from last time · u to undo");
            }
        }
        let (due, attempt) = if fresh_draft {
            (entry.due.max(soonest), Attempt::First)
        } else {
            (Timestamp::now(), Attempt::Again)
        };
        let effect = self.show_again(&entry.errand);
        self.outbox.errands.push(Outgoing {
            id: entry.id,
            errand: entry.errand,
            effect,
            due,
            state: State::Waiting,
            attempt,
            labels: Vec::new(),
            offer_at: fresh_draft.then_some(soonest),
            held: None,
        });
    }

    /// Shows what an errand of an earlier run does to the copy, on the messages that still are who
    /// they were: ids may have been given out anew since.
    fn show_again(&mut self, errand: &Errand) -> Option<EffectId> {
        let (mailbox, message_ids, change) = match errand {
            Errand::Send(_) | Errand::Save(_) | Errand::Copy { .. } | Errand::Label(_) => {
                return None;
            }
            Errand::Move {
                transfer,
                message_ids,
            } => (&transfer.from.mailbox, message_ids, Change::Leave),
            Errand::Delete {
                selection,
                message_ids,
            } => (&selection.mailbox, message_ids, Change::Leave),
            Errand::Flag {
                update,
                message_ids,
            } => (
                &update.selection.mailbox,
                message_ids,
                Change::Flag(update.keyword, update.change),
            ),
        };
        let ids = self.boxes.ids_of(mailbox, message_ids);
        Some(self.boxes.change(mailbox.clone(), ids, change))
    }

    /// Sets or clears a keyword, on screen at once.
    pub(in crate::app) fn send_flag(&mut self, update: FlagUpdate) {
        let Selection { mailbox, ids } = update.selection.clone();
        let (keyword, change) = (update.keyword, update.change);
        let rows = self.rows_of(&update.selection);
        self.list
            .edit(&rows, |envelope| envelope.apply(keyword, change));
        let message_ids = self.message_ids_of(&update.selection);
        let effect = self
            .boxes
            .change(mailbox, ids, Change::Flag(keyword, change));
        self.recount();
        let errand = Errand::Flag {
            update,
            message_ids,
        };
        self.add_errand(errand, Some(effect), Timestamp::now());
        self.send_due();
    }
}

/// The mailboxes, but the one its messages were in, that `errand` changed.
fn changed_by(errand: &Errand, receipt: &Receipt) -> Vec<String> {
    match errand {
        Errand::Move { transfer, .. } | Errand::Copy { transfer, .. } => vec![transfer.to.clone()],
        Errand::Delete { .. } => {
            let labels = receipt.labels.iter();
            labels
                .map(|label| label.selection.mailbox.clone())
                .collect()
        }
        Errand::Label(_) | Errand::Flag { .. } | Errand::Send(_) | Errand::Save(_) => Vec::new(),
    }
}

/// An errand as the request that does it, and what to say meanwhile.
fn first_attempt(errand: Errand) -> (&'static str, Request) {
    match errand {
        Errand::Move { transfer, .. } => ("Moving", Request::Move(transfer)),
        Errand::Copy { transfer, .. } => ("Copying", Request::Copy(transfer)),
        Errand::Label(labeling) => ("Labeling", Request::Label(labeling)),
        Errand::Save(draft) => ("Saving draft", Request::Submit(draft, Submit::SaveDraft)),
        Errand::Delete { selection, .. } => ("Deleting", Request::Delete(selection)),
        Errand::Flag { update, .. } => ("Updating", Request::Flag(update)),
        Errand::Send(draft) => ("Sending", Request::Submit(draft, Submit::Send)),
    }
}

#[cfg(test)]
mod tests {
    use ratatui::crossterm::event::{KeyCode, KeyEvent};
    use tempfile::TempDir;

    use super::*;
    use crate::app::action::{ComposeAction, DraftAction};
    use crate::app::compose::Drafting;
    use crate::app::tests::{app, press, settings, settle, spec_of};
    use crate::mail::Keyword;
    use crate::worker::{Failure, Response, Ticket};

    /// The app with its connection down.
    fn offline() -> (TempDir, App) {
        let (dir, mut app) = app();
        app.disconnected();
        (dir, app)
    }

    /// Presses `keys` without waiting for any answer, as none comes offline.
    fn type_keys(app: &mut App, keys: &str) {
        for c in keys.chars() {
            app.on_key(KeyEvent::from(KeyCode::Char(c)));
        }
    }

    /// The backend answers a check for new mail.
    fn come_back(app: &mut App) {
        app.check_open_mailbox();
        settle(app);
        app.send_waiting();
        settle(app);
    }

    /// Fails the errand just sent as if the connection had, whatever the backend made of it.
    fn cut_off(app: &mut App, reach: Reach) {
        let sent: Vec<Ticket> = app.awaiting.keys().copied().collect();
        let errands = sent.into_iter().filter(|ticket| {
            let awaiting = app.awaiting.get(ticket);
            awaiting.is_some_and(|awaiting| matches!(awaiting, Awaiting::Errand(_)))
        });
        for ticket in errands.collect::<Vec<_>>() {
            let failure = Failure {
                action: "move",
                error: "cut off".into(),
                reach,
            };
            app.on_response(ticket, Response::Failed(failure));
        }
    }

    /// How many messages the mailbox called `name` holds, asked of the backend.
    fn held_in(app: &mut App, name: &str) -> usize {
        app.sidebar.select_named(name);
        app.open_mailbox();
        settle(app);
        app.list.len()
    }

    /// A draft to the demo's own address.
    fn draft(app: &mut App) -> Box<Draft> {
        app.compose(ComposeAction::New);
        settle(app);
        let mut draft = app.drafting.composer().expect("a draft").draft.clone();
        draft.to = vec!["rae@nitidus.test".into()];
        app.drafting = Drafting::default();
        Box::new(draft)
    }

    #[test]
    fn moves_and_flags_made_offline_show_at_once_and_go_out_later() {
        let (_dir, mut app) = offline();
        let before = app.list.len();

        type_keys(&mut app, "fja");
        app.send_waiting();
        // The flag, and that the next message was read; the move still waits its few seconds.
        let offline = (app.list.len(), app.outbox.held(), app.writing());
        come_back(&mut app);

        assert_eq!(offline, (before - 1, 2, false));
        assert_eq!(app.outbox.held(), 0);
        assert_eq!(
            (app.list.len(), held_in(&mut app, "Archive")),
            (before - 1, 3)
        );
    }

    #[test]
    fn undoing_a_move_made_offline_needs_no_connection() {
        let (_dir, mut app) = offline();
        let before = app.list.len();

        type_keys(&mut app, "au");
        come_back(&mut app);

        assert_eq!((app.list.len(), held_in(&mut app, "Archive")), (before, 2));
    }

    #[test]
    fn a_move_whose_answer_was_lost_is_not_done_twice() {
        let (_dir, mut app) = app();
        let before = app.list.len();
        press(&mut app, "a");
        app.send_waiting();

        cut_off(&mut app, Reach::Lost);
        let waiting = (app.connection, app.list.len(), app.standing());
        settle(&mut app);
        come_back(&mut app);

        let standing = Some("Offline · 1 change waiting".to_owned());
        assert_eq!(waiting, (Connection::Down, before - 1, standing));
        assert_eq!(
            (app.list.len(), held_in(&mut app, "Archive")),
            (before - 1, 3)
        );
    }

    #[test]
    fn a_draft_whose_answer_was_lost_opens_again_and_is_not_sent_again() {
        let (_dir, mut app) = app();
        let draft = draft(&mut app);
        app.send_soon(draft);
        app.send_waiting();

        cut_off(&mut app, Reach::Lost);
        app.send_waiting();

        assert!(app.drafting.is_open());
        assert_eq!(app.outbox.errands.len(), 0);
    }

    #[test]
    fn a_draft_whose_server_was_never_reached_waits_to_be_sent() {
        let (_dir, mut app) = app();
        let draft = draft(&mut app);
        app.send_soon(draft);
        app.send_waiting();

        cut_off(&mut app, Reach::Unreached);

        assert!(!app.drafting.is_open());
        assert_eq!(app.outbox.scheduled().len(), 1);
    }

    #[test]
    fn a_copy_made_offline_goes_out_later() {
        let (_dir, mut app) = offline();
        let archive = app
            .sidebar
            .find(Role::Archive)
            .expect("an archive")
            .id
            .clone();
        let before = app.list.len();

        app.copy_to(&archive);
        let held = app.outbox.held();
        come_back(&mut app);

        assert_eq!((held, app.outbox.errands.len()), (1, 0));
        assert_eq!((app.list.len(), held_in(&mut app, "Archive")), (before, 3));
    }

    #[test]
    fn a_copy_whose_answer_was_lost_is_not_made_twice() {
        let (_dir, mut app) = app();
        let archive = app
            .sidebar
            .find(Role::Archive)
            .expect("an archive")
            .id
            .clone();
        app.copy_to(&archive);

        cut_off(&mut app, Reach::Lost);
        settle(&mut app);
        come_back(&mut app);

        assert_eq!(held_in(&mut app, "Archive"), 3);
    }

    #[test]
    fn a_draft_saved_offline_closes_and_is_in_drafts_later() {
        let (_dir, mut app) = app();
        let before = held_in(&mut app, "Drafts");
        let draft = draft(&mut app);
        app.disconnected();
        app.drafting.reopen(Composer::new(*draft));

        app.draft_action(DraftAction::Save);
        let waiting = (app.drafting.is_open(), app.outbox.held());
        come_back(&mut app);

        assert_eq!(waiting, (false, 1));
        assert_eq!(held_in(&mut app, "Drafts"), before + 1);
    }

    #[test]
    fn a_draft_that_cannot_be_saved_opens_again() {
        let (_dir, mut app) = app();
        let draft = draft(&mut app);
        app.drafting.reopen(Composer::new(*draft));
        app.draft_action(DraftAction::Save);

        cut_off(&mut app, Reach::Refused);

        assert!(app.drafting.is_open());
        assert_eq!(app.outbox.errands.len(), 0);
    }

    #[test]
    fn what_was_done_offline_outlives_quitting() {
        let (_dir, mut app) = offline();
        let before = app.list.len();
        type_keys(&mut app, "fja");
        app.finish_writes();
        let said = app.left_waiting().unwrap_or_default();
        assert!(said.contains("3 changes"), "{said}");
        let config = spec_of(&app);
        drop(app);

        let mut app = App::new(&config, settings(), None);
        let at_once = app.list.len();
        settle(&mut app);
        come_back(&mut app);

        let flagged = app.list.current().is_some_and(|e| e.has(Keyword::Flagged));
        assert_eq!(
            (at_once, app.list.len(), flagged),
            (before - 1, before - 1, true)
        );
        assert_eq!(held_in(&mut app, "Archive"), 3);
    }

    #[test]
    fn a_refused_move_is_put_back() {
        let (_dir, mut app) = app();
        let before = app.list.len();
        press(&mut app, "a");
        app.send_waiting();

        cut_off(&mut app, Reach::Refused);

        assert_eq!((app.list.len(), app.outbox.held()), (before, 0));
    }
}
