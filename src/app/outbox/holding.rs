//! Mail to send later that the server holds, so it goes out with nitidus closed.
//!
//! A draft waits here first, as any send does, so undoing it costs nothing. It is then handed to
//! the server, and its entry leaves the journal once the server has it. A server that can't hold it
//! changes nothing: the entry stays, and nitidus sends it when its time comes. One that sent it at
//! once is owned up to.

use jiff::{SignedDuration, Timestamp};

use super::{State, Undo};
use crate::app::compose::replied;
use crate::app::connection::Connection;
use crate::app::overlay::Overlay;
use crate::app::{App, Awaiting};
use crate::mail::{ComposeKind, Draft, HeldMail, Hold, MessageRef, Role};
use crate::store::Errand;
use crate::ui::composer::Composer;
use crate::ui::dates;
use crate::ui::overlay::Picker;
use crate::worker::{Failure, Opening, Reach, Request};

/// How long to wait before offering the server a message again when it couldn't be reached.
const OFFER_AGAIN_AFTER: SignedDuration = SignedDuration::from_secs(60);

/// A message to send later, by who waits with it.
#[derive(Clone)]
pub enum Scheduled {
    /// nitidus, as the errand with this number.
    Here(i64),

    /// The server.
    There(HeldMail),
}

impl App {
    /// Hands the server the drafts scheduled for after `then` whose time to be undone is over by
    /// `then`.
    pub(super) fn hand_over(&mut self, then: Timestamp) {
        let errands = self.outbox.errands.iter();
        let ready = errands.filter(|errand| {
            errand.state == State::Waiting
                && errand.due > then
                && errand.offer_at.is_some_and(|at| at <= then)
        });
        let ready: Vec<_> = ready.map(|errand| errand.id).collect();
        for id in ready {
            self.offer(id);
        }
    }

    /// Asks the server to hold one draft. It is noted as sent first: from here on the server may
    /// have it, and nitidus must not send it too.
    fn offer(&mut self, id: i64) {
        let Some(outgoing) = self.outbox.get_mut(id) else {
            return;
        };
        let Errand::Send(draft) = outgoing.errand.clone() else {
            return;
        };
        outgoing.state = State::Sent;
        let due = outgoing.due;
        let noted = self.boxes.store.journal_sent(id);
        self.boxes.settle(noted);
        let ticket = self.track("Scheduling", Request::Hold(draft, due));
        self.awaiting.insert(ticket, Awaiting::Hold(id));
    }

    /// The server answered the offer of a draft: it holds it, it can't, or it sent it already.
    pub(in crate::app) fn offered(&mut self, settles: Option<&Awaiting>, hold: Hold) {
        let Some(&Awaiting::Hold(id)) = settles else {
            return;
        };
        let mail = match hold {
            Hold::Held(mail) => Some(mail),
            Hold::Kept => return self.keep_here(id, None),
            Hold::SentNow => None,
        };
        let crossed_out = self.boxes.store.journal_done(id);
        self.boxes.settle(crossed_out);
        let when = mail.as_ref().map(|mail| dates::moment(mail.send_at));
        let Some(outgoing) = self.outbox.get_mut(id) else {
            return;
        };
        outgoing.state = State::Done;
        outgoing.held = mail;
        if let Errand::Send(draft) = outgoing.errand.clone() {
            self.see_held(&draft);
        }
        match when {
            Some(when) => self.info(format!(
                "The server will send it {when}, even with nitidus closed"
            )),
            None => self.error("Already sent: the server didn't wait for the time you chose"),
        }
    }

    /// Shows what handing `draft` over changed: it is in Sent, and what it answers is answered.
    fn see_held(&mut self, draft: &Draft) {
        if let Some(source) = replied(&draft.kind) {
            self.answered(source);
        }
        self.check_role(Role::Drafts);
        self.check_role(Role::Sent);
    }

    /// Checks the mailbox with `role`, if there is one.
    fn check_role(&mut self, role: Role) {
        if let Some(mailbox) = self.sidebar.find(role).map(|mailbox| mailbox.id.clone()) {
            self.check_mailbox(mailbox);
        }
    }

    /// Offering a draft failed. One the server may have taken all the same is not sent from here
    /// too: it opens again, for the user to look first.
    pub(in crate::app) fn offer_failed(&mut self, id: i64, failure: &Failure) {
        match failure.reach {
            Reach::Unreached => self.keep_here(id, Some(Timestamp::now() + OFFER_AGAIN_AFTER)),
            Reach::Refused => {
                self.keep_here(id, None);
                let when = self.due(id).map_or_default(dates::moment);
                self.error(format!(
                    "{}. nitidus will send it {when}, if it is running then",
                    failure.error
                ));
            }
            Reach::Lost => {
                self.give_up(id);
                self.error("The connection was lost; look with O before sending this again");
            }
        }
    }

    /// Leaves a draft waiting here, to be offered again at `offer_at` if at all.
    fn keep_here(&mut self, id: i64, offer_at: Option<Timestamp>) {
        let held = self.boxes.store.journal_held(id);
        self.boxes.settle(held);
        let Some(outgoing) = self.outbox.get_mut(id) else {
            return;
        };
        outgoing.state = State::Waiting;
        outgoing.offer_at = offer_at;
        if offer_at.is_none() {
            let when = dates::moment(outgoing.due);
            self.info(format!("Will send {when}, if nitidus is running then"));
        }
    }

    /// When the errand numbered `id` is due.
    fn due(&mut self, id: i64) -> Option<Timestamp> {
        self.outbox.get_mut(id).map(|errand| errand.due)
    }

    /// Lists what is still to be sent, asking the server what it holds when there is a connection.
    pub(in crate::app) fn list_scheduled(&mut self) {
        if self.connection == Connection::Up {
            let ticket = self.track("Reading what is scheduled", Request::HeldMail);
            self.awaiting.insert(ticket, Awaiting::HeldMail);
        } else {
            self.pick_scheduled(Vec::new());
        }
    }

    /// Lists the drafts waiting here and the mail the server holds, soonest first; picking one
    /// stops it and opens it again.
    pub(in crate::app) fn pick_scheduled(&mut self, held: Vec<HeldMail>) {
        if self.overlay.is_some() {
            return;
        }
        let here = self.outbox.scheduled().into_iter();
        let mut all: Vec<_> = here
            .map(|(id, draft, due)| (due, draft.subject.clone(), Scheduled::Here(id)))
            .collect();
        let there = held.into_iter();
        all.extend(there.map(|mail| (mail.send_at, mail.subject.clone(), Scheduled::There(mail))));
        if all.is_empty() {
            self.info("Nothing is waiting to be sent");
            return;
        }
        all.sort_by_key(|(due, ..)| *due);
        let items = all.into_iter().map(|(due, subject, which)| {
            let when = dates::moment(due);
            (format!("{when:<17}{subject}"), which)
        });
        let picker = Picker::new("Waiting to be sent · enter reopens", items.collect());
        self.overlay = Some(Overlay::Scheduled(picker));
    }

    /// Stops a message that was to be sent later, and opens it again.
    pub(in crate::app) fn unschedule(&mut self, which: Scheduled) {
        match which {
            Scheduled::Here(id) => {
                self.undo_errand(id);
            }
            Scheduled::There(mail) => {
                self.request("Taking it back", Request::Release(mail));
            }
        }
    }

    /// Undoes the errand numbered `id` when the server has it or is just being given it, answering
    /// whether that was so.
    pub(super) fn undo_held(&mut self, id: i64) -> bool {
        let Some(outgoing) = self.outbox.get_mut(id) else {
            return false;
        };
        if let Some(mail) = outgoing.held.take() {
            self.outbox.errands.retain(|errand| errand.id != id);
            self.unschedule(Scheduled::There(mail));
            return true;
        }
        let being_offered = outgoing.offer_at.is_some() && outgoing.state == State::Sent;
        if being_offered {
            self.outbox.push_history(Undo::Errand(id));
            self.info("The server is just taking it; undo again in a moment");
        }
        being_offered
    }

    /// The server gave a message back: open it, unless another draft is open.
    pub(in crate::app) fn released(&mut self, message: Option<MessageRef>) {
        self.check_role(Role::Drafts);
        self.check_role(Role::Sent);
        let Some(message) = message else {
            self.info("It won't be sent. Its message was deleted, so there is no draft to open");
            return;
        };
        if self.drafting.is_open() {
            self.info("It won't be sent; it is in Drafts");
            return;
        }
        let opening = Opening {
            kind: ComposeKind::Draft(message),
            source: None,
            offline: false,
        };
        let ticket = self.track("Opening the draft", Request::Template(Box::new(opening)));
        self.awaiting.insert(ticket, Awaiting::TakenBack);
        self.info("It won't be sent; it is in Drafts");
    }

    /// The draft of a message taken back arrived.
    pub(in crate::app) fn taken_back(&mut self, draft: Draft) {
        if self.drafting.is_open() {
            return;
        }
        self.drafting.reopen(Composer::new(draft));
        self.keep_draft();
        self.info("Not sent; the draft is open again");
    }
}

#[cfg(test)]
mod tests {
    use tempfile::TempDir;

    use super::*;
    use crate::app::action::ComposeAction;
    use crate::app::compose::Drafting;
    use crate::app::tests::{app, screen, settings, settle, spec_of};

    /// The app with a draft to send in two days being offered to the server, and its number.
    fn offering() -> (TempDir, App, i64) {
        let (dir, mut app) = app();
        app.compose(ComposeAction::New);
        settle(&mut app);
        let mut draft = app.drafting.composer().expect("a draft").draft.clone();
        "From here".clone_into(&mut draft.subject);
        app.drafting = Drafting::default();
        app.overlay = None;
        let due = Timestamp::now() + SignedDuration::from_hours(48);
        app.send_later(Box::new(draft), due);
        let (id, ..) = app.outbox.scheduled()[0];
        let noted = app.boxes.store.journal_sent(id);
        noted.expect("noted");
        app.outbox.get_mut(id).expect("the errand").state = State::Sent;
        (dir, app, id)
    }

    /// What the server answers when it holds a message.
    fn mail() -> HeldMail {
        HeldMail {
            submission: "S".to_owned(),
            message: "M".to_owned(),
            subject: "Lunch".to_owned(),
            send_at: Timestamp::now() + SignedDuration::from_hours(48),
        }
    }

    /// How many drafts the next run finds waiting.
    fn left_for_the_next_run(app: App) -> usize {
        let spec = spec_of(&app);
        drop(app);
        App::new(&spec, settings(), None).outbox.scheduled().len()
    }

    /// An offer that got as far as `reach`.
    fn failure(reach: Reach) -> Failure {
        Failure {
            action: "send later",
            error: "no".to_owned(),
            reach,
        }
    }

    #[test]
    fn what_the_server_holds_is_no_longer_sent_from_here() {
        let (_dir, mut app, id) = offering();

        app.offered(Some(&Awaiting::Hold(id)), Hold::Held(mail()));

        assert_eq!(app.outbox.scheduled().len(), 0);
        assert_eq!(left_for_the_next_run(app), 0);
    }

    #[test]
    fn mail_the_server_sent_at_once_is_owned_up_to_and_not_sent_again() {
        let (_dir, mut app, id) = offering();

        app.offered(Some(&Awaiting::Hold(id)), Hold::SentNow);

        let shown = screen(&mut app);
        assert!(shown.contains("Already sent"), "{shown}");
        assert_eq!(left_for_the_next_run(app), 0);
    }

    #[test]
    fn what_the_server_cannot_hold_waits_here_and_is_offered_once() {
        let (_dir, mut app, id) = offering();

        app.offered(Some(&Awaiting::Hold(id)), Hold::Kept);
        app.hand_over(Timestamp::now() + SignedDuration::from_hours(1));

        assert_eq!(app.outbox.scheduled().len(), 1);
        assert_eq!(left_for_the_next_run(app), 1);
    }

    #[test]
    fn an_offer_that_never_arrived_is_made_again() {
        let (_dir, mut app, id) = offering();

        app.offer_failed(id, &failure(Reach::Unreached));
        app.hand_over(Timestamp::now());
        let at_once = app.outbox.scheduled().len();
        app.hand_over(Timestamp::now() + SignedDuration::from_mins(2));

        assert_eq!(at_once, 1);
        assert_eq!(app.outbox.scheduled().len(), 0);
    }

    #[test]
    fn a_message_the_server_may_hold_opens_again_and_is_not_sent() {
        let (_dir, mut app, id) = offering();

        app.offer_failed(id, &failure(Reach::Lost));

        assert!(app.drafting.is_open());
        assert_eq!(left_for_the_next_run(app), 0);
    }

    #[test]
    fn undoing_what_the_server_holds_asks_for_it_back() {
        let (_dir, mut app, id) = offering();
        app.offered(Some(&Awaiting::Hold(id)), Hold::Held(mail()));

        app.undo();

        let doing = app.pending.last().map(|pending| pending.doing);
        assert_eq!(doing, Some("Taking it back"));
    }

    #[test]
    fn undoing_during_the_offer_waits_for_its_answer() {
        let (_dir, mut app, id) = offering();

        app.undo();
        app.offered(Some(&Awaiting::Hold(id)), Hold::Kept);
        app.undo();

        assert!(app.drafting.is_open());
    }

    #[test]
    fn mail_held_elsewhere_is_listed_with_what_waits_here() {
        let (_dir, mut app, id) = offering();
        app.offered(Some(&Awaiting::Hold(id)), Hold::Kept);

        app.pick_scheduled(vec![mail()]);

        let shown = screen(&mut app);
        assert!(shown.contains("Lunch"), "{shown}");
        assert!(shown.contains("From here"), "{shown}");
    }
}
