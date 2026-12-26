//! Moves, deletes and sends on their way out, and taking them back.
//!
//! Each leaves the screen at once but waits a few seconds before it goes to the backend, so undoing
//! it then costs nothing. It is written to the journal first: if nitidus dies, the next run
//! finishes it. Undoing a move that already went out finds the messages again where they went, by
//! `Message-ID`, because a backend may give a moved message a new id. Without a connection they
//! wait for one ([`delivery`]).

mod delivery;
mod holding;
mod redo;

use jiff::{SignedDuration, Timestamp};

pub use self::holding::Scheduled;
use self::redo::Redo;
use super::connection::Connection;
use super::everywhere::Marking;
use super::triage::plural;
use super::{App, Awaiting};
use crate::mail::{
    Draft, Envelope, FlagChange, FlagUpdate, HeldMail, Labeling, Mark, Role, Selection, Transfer,
};
use crate::model::{Change, EffectId};
use crate::store::Errand;
use crate::ui::composer::Composer;
use crate::ui::dates;
use crate::worker::{BringBack, Reach, Request};

/// The most steps undo goes back.
const MAX_HISTORY: usize = 50;

/// What is on its way out, and what can be undone.
#[derive(Default)]
pub struct Outbox {
    /// Errands of this run, oldest first, kept a while after they are done to be undone.
    errands: Vec<Outgoing>,

    /// What undo takes back, newest last.
    history: Vec<Undo>,

    /// What redo does again, newest last. Doing anything else empties it.
    undone: Vec<Redo>,

    /// The `Message-ID`s of messages an undo is moving back, so they aren't taken for new mail.
    returning: Vec<String>,

    /// The last number given to an errand the journal couldn't take; these count down.
    unwritten: i64,
}

/// An errand and how far it has got.
struct Outgoing {
    /// Its number, the journal's when it was written there.
    id: i64,

    /// What it does.
    errand: Errand,

    /// Its effect on the list, for messages that left it.
    effect: Option<EffectId>,

    /// When it goes to the backend.
    due: Timestamp,

    /// How far it has got.
    state: State,

    /// Whether it has been tried before.
    attempt: Attempt,

    /// The labels undo puts back once its messages are, as moving them doesn't.
    labels: Vec<Labeling>,

    /// When to ask the server to hold a draft scheduled for later, if it is still to be asked.
    offer_at: Option<Timestamp>,

    /// The draft as the server holds it, once it does.
    held: Option<HeldMail>,
}

/// Whether an errand may have been done already.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Attempt {
    /// It hasn't: its messages are where they were, under the ids they had.
    First,

    /// It may have, so its messages are looked up, and a draft is saved rather than sent.
    Again,
}

/// How far an errand has got.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum State {
    /// Waiting to go out.
    Waiting,

    /// Handed to the backend.
    Sent,

    /// Done.
    Done,
}

/// One step undo takes back.
pub enum Undo {
    /// The errand with this number.
    Errand(i64),

    /// A flag change, as the update that reverses it.
    Flag(FlagUpdate),

    /// A label put on or taken off, as the labeling that reverses it.
    Label(Labeling),

    /// Several steps done as one.
    Several(Vec<Self>),

    /// Messages hidden or shown again, and until when each was hidden before.
    Snooze(Vec<(String, Option<Timestamp>)>),
}

impl Undo {
    /// The errands it takes back.
    fn errands(&self) -> Vec<i64> {
        match self {
            Self::Errand(id) => vec![*id],
            Self::Several(steps) => steps.iter().flat_map(Self::errands).collect(),
            Self::Flag(_) | Self::Label(_) | Self::Snooze(_) => Vec::new(),
        }
    }
}

impl Outbox {
    /// Remembers a step to undo, forgetting the oldest beyond [`MAX_HISTORY`].
    pub fn remember(&mut self, step: Undo) {
        self.undone.clear();
        self.push_history(step);
    }

    /// Adds a step to undo, leaving what redo holds.
    fn push_history(&mut self, step: Undo) {
        self.history.push(step);
        let forget = self.history.len().saturating_sub(MAX_HISTORY);
        let forgotten: Vec<i64> = self
            .history
            .drain(..forget)
            .flat_map(|step| step.errands())
            .collect();
        self.errands
            .retain(|errand| errand.state != State::Done || !forgotten.contains(&errand.id));
    }

    /// Whether `envelope` is one an undo was moving back, which it now has.
    pub fn came_back(&mut self, envelope: &Envelope) -> bool {
        let before = self.returning.len();
        self.returning
            .retain(|id| envelope.message_id.as_ref() != Some(id));
        self.returning.len() < before
    }

    /// How many messages `step` took off the screen that haven't left their mailbox yet.
    fn still_here(&self, step: &Undo) -> usize {
        let taken_back = step.errands();
        let errands = self.errands.iter();
        errands
            .filter(|errand| errand.state == State::Waiting && taken_back.contains(&errand.id))
            .filter_map(|errand| errand.errand.leaving())
            .map(|selection| selection.ids.len())
            .sum()
    }

    /// The labelings still to go out, oldest first.
    pub fn labelings(&self) -> impl Iterator<Item = &Labeling> {
        let waiting = self.errands.iter();
        waiting
            .filter(|errand| errand.state != State::Done)
            .filter_map(|errand| match &errand.errand {
                Errand::Label(labeling) => Some(labeling),
                Errand::Move { .. }
                | Errand::Copy { .. }
                | Errand::Delete { .. }
                | Errand::Flag { .. }
                | Errand::Send(_)
                | Errand::Save(_) => None,
            })
    }

    /// The errand numbered `id`.
    fn get_mut(&mut self, id: i64) -> Option<&mut Outgoing> {
        self.errands.iter_mut().find(|errand| errand.id == id)
    }

    /// The drafts waiting to be sent, with their numbers and times, soonest first.
    pub fn scheduled(&self) -> Vec<(i64, &Draft, Timestamp)> {
        let mut waiting: Vec<_> = self
            .errands
            .iter()
            .filter(|errand| errand.state == State::Waiting && errand.attempt == Attempt::First)
            .filter_map(|errand| match &errand.errand {
                Errand::Send(draft) => Some((errand.id, &**draft, errand.due)),
                Errand::Move { .. }
                | Errand::Copy { .. }
                | Errand::Label(_)
                | Errand::Delete { .. }
                | Errand::Flag { .. }
                | Errand::Save(_) => None,
            })
            .collect();
        waiting.sort_by_key(|&(.., due)| due);
        waiting
    }

    /// Whether the errand numbered `id`, having failed after getting as far as `reach`, is kept to
    /// be tried again. A draft that may have been sent is not.
    pub fn keeps(&self, id: i64, reach: Reach) -> bool {
        let errand = self.errands.iter().find(|errand| errand.id == id);
        errand.is_some_and(|errand| match reach {
            Reach::Refused => false,
            Reach::Unreached => true,
            Reach::Lost => {
                errand.attempt == Attempt::Again || !matches!(errand.errand, Errand::Send(_))
            }
        })
    }

    /// How many errands would have gone out by now, had there been a connection.
    pub fn held(&self) -> usize {
        self.waiting_until(Timestamp::now())
    }

    /// How many errands are still to go out and due by `then`.
    pub fn waiting_until(&self, then: Timestamp) -> usize {
        let held = self
            .errands
            .iter()
            .filter(|errand| errand.state == State::Waiting && errand.due <= then);
        held.count()
    }
}
impl App {
    /// How long an errand waits before it goes out.
    pub(super) fn grace(&self) -> SignedDuration {
        SignedDuration::from_secs(i64::from(self.settings.undo.seconds))
    }

    /// Moves messages to the mailbox `to`, setting and clearing `marks`, saying `said` of it. Those
    /// there already stay.
    pub(super) fn send_move(
        &mut self,
        selections: Vec<Selection>,
        to: &str,
        marks: &[Mark],
        said: &str,
    ) {
        let leaving = selections
            .into_iter()
            .filter(|selection| selection.mailbox != to);
        let errands = leaving
            .map(|from| Errand::Move {
                message_ids: self.message_ids_of(&from),
                transfer: Transfer {
                    from,
                    to: to.to_owned(),
                    marks: marks.to_vec(),
                },
            })
            .collect();
        self.take_off_screen(errands, said);
    }

    /// Deletes messages.
    pub(super) fn send_delete(&mut self, selections: Vec<Selection>) {
        let errands = selections
            .into_iter()
            .map(|selection| Errand::Delete {
                message_ids: self.message_ids_of(&selection),
                selection,
            })
            .collect();
        self.take_off_screen(errands, "Deleted");
    }

    /// Copies messages to the mailbox `to`.
    pub(super) fn send_copy(&mut self, selections: Vec<Selection>, to: &str) {
        for from in selections {
            let errand = Errand::Copy {
                message_ids: self.message_ids_of(&from),
                transfer: Transfer {
                    from,
                    to: to.to_owned(),
                    marks: Vec::new(),
                },
            };
            self.send_now(errand, "They are copied once there is a connection");
        }
    }

    /// The `Message-ID`s of `selection`, from the list, else from the copy of its mailbox.
    pub(super) fn message_ids_of(&self, selection: &Selection) -> Vec<String> {
        let listed = self.list.envelopes_among(&self.rows_of(selection));
        if listed.is_empty() {
            return self.boxes.message_ids(&selection.mailbox, &selection.ids);
        }
        let ids = listed.into_iter();
        ids.filter_map(|envelope| envelope.message_id).collect()
    }

    /// Hands over an errand undo can't take back, or says `waits` when there is no connection.
    pub(super) fn send_now(&mut self, errand: Errand, waits: &str) {
        self.add_errand(errand, None, Timestamp::now());
        if self.connection != Connection::Up {
            self.info(waits);
        }
        self.send_due();
    }

    /// Queues errands that take messages out of the list, undone together.
    fn take_off_screen(&mut self, errands: Vec<Errand>, said: &str) {
        let due = Timestamp::now() + self.grace();
        let mut count = 0;
        let mut steps = Vec::new();
        for errand in errands {
            let Some(Selection { mailbox, ids }) = errand.leaving().cloned() else {
                continue;
            };
            count += ids.len();
            let effect = self.boxes.change(mailbox, ids, Change::Leave);
            steps.push(Undo::Errand(self.add_errand(errand, Some(effect), due)));
        }
        if steps.is_empty() {
            return;
        }
        self.outbox.remember(Undo::Several(steps));
        self.marking = Marking::ByHand;
        self.info(format!(
            "{said} {count} message{} · u to undo",
            plural(count)
        ));
        self.list.clear_marks();
        self.show_list();
    }

    /// Sends `draft` after the usual wait.
    pub(super) fn send_soon(&mut self, draft: Box<Draft>) {
        let seconds = self.settings.undo.seconds;
        self.queue(Errand::Send(draft), None, Timestamp::now() + self.grace());
        self.info(format!("Sending in {seconds} seconds · u to undo"));
    }

    /// Sends `draft` at `due`: from the server if it can hold it, else from here, or when nitidus
    /// next runs after that.
    pub(super) fn send_later(&mut self, draft: Box<Draft>, due: Timestamp) {
        let offer_at = Timestamp::now() + self.grace();
        let id = self.queue(Errand::Send(draft), None, due);
        if let Some(outgoing) = self.outbox.get_mut(id) {
            outgoing.offer_at = Some(offer_at);
        }
        let when = dates::moment(due);
        self.info(format!("Will send {when} · u to undo"));
    }

    /// Queues an errand that undo takes back.
    fn queue(&mut self, errand: Errand, effect: Option<EffectId>, due: Timestamp) -> i64 {
        let id = self.add_errand(errand, effect, due);
        self.outbox.remember(Undo::Errand(id));
        id
    }

    /// Writes an errand down for `due`, answering its number.
    pub(super) fn add_errand(
        &mut self,
        errand: Errand,
        effect: Option<EffectId>,
        due: Timestamp,
    ) -> i64 {
        let written = self.boxes.store.journal(&errand, due);
        let id = self.boxes.settle(written).unwrap_or_else(|| {
            self.outbox.unwritten -= 1;
            self.outbox.unwritten
        });
        self.outbox.errands.push(Outgoing {
            id,
            errand,
            effect,
            due,
            state: State::Waiting,
            attempt: Attempt::First,
            labels: Vec::new(),
            offer_at: None,
            held: None,
        });
        id
    }

    /// Takes back the last thing done.
    pub(super) fn undo(&mut self) {
        match self.outbox.history.pop() {
            None => self.info("Nothing to undo"),
            Some(step) => {
                if let Some(redo) = self.take_back(step) {
                    self.outbox.undone.push(redo);
                }
            }
        }
    }

    /// Takes back one step, answering how to do it again, if that can be.
    fn take_back(&mut self, step: Undo) -> Option<Redo> {
        match step {
            Undo::Flag(update) => {
                let redo = Redo::Flag(update.reversed());
                self.reverse_flag(update);
                Some(redo)
            }
            Undo::Label(labeling) => {
                let redo = Redo::Label(labeling.reversed());
                self.reverse_labeling(labeling);
                Some(redo)
            }
            Undo::Snooze(before) => Some(Redo::Snooze(self.reverse_snooze(before))),
            Undo::Errand(id) => self.undo_errand(id),
            Undo::Several(steps) => self.take_back_all(steps),
        }
    }

    /// Takes back steps done as one, saying how many messages that put back in all.
    fn take_back_all(&mut self, steps: Vec<Undo>) -> Option<Redo> {
        let count: usize = steps.iter().map(|step| self.outbox.still_here(step)).sum();
        let several = steps.len() > 1;
        let mut redo: Vec<Redo> = steps
            .into_iter()
            .rev()
            .filter_map(|step| self.take_back(step))
            .collect();
        redo.reverse();
        if several && count > 0 {
            self.info(format!("Put back {count} message{}", plural(count)));
        }
        (!redo.is_empty()).then_some(Redo::Several(redo))
    }

    /// Takes an errand back: forgets one still waiting, brings back what one already moved. Answers
    /// how to do it again; a draft is open to be sent by hand instead.
    pub(super) fn undo_errand(&mut self, id: i64) -> Option<Redo> {
        if self.undo_held(id) {
            return None;
        }
        let errands = &mut self.outbox.errands;
        let Some(index) = errands.iter().position(|errand| errand.id == id) else {
            self.info("Nothing to undo");
            return None;
        };
        let outgoing = errands.remove(index);
        let errand = outgoing.errand.clone();
        if outgoing.state == State::Waiting {
            self.forget_errand(outgoing);
            errand
                .leaving()
                .is_some()
                .then_some(Redo::Forgotten(errand))
        } else {
            if !self.bring_back(outgoing.errand) {
                return None;
            }
            for labeling in outgoing.labels {
                self.send_labeling(labeling);
            }
            Some(Redo::BroughtBack(errand))
        }
    }

    /// Drops an errand that never went out, and puts back what it took off the screen.
    fn forget_errand(&mut self, outgoing: Outgoing) {
        let crossed_out = self.boxes.store.journal_done(outgoing.id);
        self.boxes.settle(crossed_out);
        if let Some(effect) = outgoing.effect {
            self.boxes.forget(effect);
        }
        match outgoing.errand {
            Errand::Send(draft) => {
                self.drafting.reopen(Composer::new(*draft));
                self.keep_draft();
                self.info("Not sent; the draft is open again");
            }
            Errand::Move { transfer, .. } => self.put_back(&transfer.from),
            Errand::Delete { selection, .. } => self.put_back(&selection),
            Errand::Flag { .. } | Errand::Copy { .. } | Errand::Label(_) | Errand::Save(_) => {
                self.show_list();
            }
        }
    }

    /// Shows messages again that a forgotten errand had taken out of the list.
    fn put_back(&mut self, selection: &Selection) {
        self.show_list();
        if let Some(first) = self.rows_of(selection).first() {
            self.list.select(first);
        }
        self.open_current();
        let count = selection.ids.len();
        self.info(format!("Put back {count} message{}", plural(count)));
    }

    /// Asks the backend to move messages back from where an errand took them, answering whether it
    /// can.
    fn bring_back(&mut self, errand: Errand) -> bool {
        match self.way_back(errand) {
            Ok(back) => {
                self.outbox.returning.extend(back.message_ids.clone());
                let ticket = self.track("Undoing", Request::BringBack(back.clone()));
                self.awaiting.insert(ticket, Awaiting::BringBack(back));
                true
            }
            Err(why) => {
                self.error(why);
                false
            }
        }
    }

    /// The connection failed before messages came back: move them once there is one.
    pub(super) fn bring_back_later(&mut self, back: BringBack) {
        let errand = Errand::Move {
            transfer: back.transfer,
            message_ids: back.message_ids,
        };
        let id = self.add_errand(errand, None, Timestamp::now());
        if let Some(outgoing) = self.outbox.get_mut(id) {
            outgoing.attempt = Attempt::Again;
        }
        let sent = self.boxes.store.journal_sent(id);
        self.boxes.settle(sent);
        self.info("Offline: they will be put back once there is a connection");
    }

    /// How to reverse an errand the backend has done, or why it can't be.
    fn way_back(&self, errand: Errand) -> Result<BringBack, &'static str> {
        let lost = "Too late to undo: the messages can't be found again";
        let (done, message_ids) = match errand {
            Errand::Send(_) => return Err("Already sent"),
            Errand::Flag { .. } | Errand::Copy { .. } | Errand::Label(_) | Errand::Save(_) => {
                return Err("Nothing to undo");
            }
            Errand::Move {
                transfer,
                message_ids,
            } => (transfer, message_ids),
            Errand::Delete {
                selection,
                message_ids,
            } => (self.to_trash(selection).ok_or(lost)?, message_ids),
        };
        if done.to == done.from.mailbox || message_ids.is_empty() {
            return Err(lost);
        }
        Ok(BringBack {
            transfer: reversed(done),
            message_ids,
        })
    }

    /// What deleting `selection` did: moved it to the trash, if there is one.
    fn to_trash(&self, selection: Selection) -> Option<Transfer> {
        let trash = self.sidebar.find(Role::Trash)?;
        Some(Transfer {
            from: selection,
            to: trash.id.clone(),
            marks: Vec::new(),
        })
    }

    /// Reverses a flag change.
    fn reverse_flag(&mut self, update: FlagUpdate) {
        let name = update.keyword.name();
        self.info(match update.change {
            FlagChange::Add => format!("Marked {name} again"),
            FlagChange::Remove => format!("Cleared {name} again"),
        });
        self.send_flag(update);
        self.show_list();
    }
}

/// The way back from where `done` took its messages, under the ids they had.
fn reversed(done: Transfer) -> Transfer {
    let marks = unmark(&done.marks);
    let Selection { mailbox, ids } = done.from;
    Transfer {
        from: Selection {
            mailbox: done.to,
            ids,
        },
        to: mailbox,
        marks,
    }
}

/// What clears the keywords `marks` set. One they cleared stays so: it said the opposite of what
/// was just undone, and nothing tells whether it was there.
fn unmark(marks: &[Mark]) -> Vec<Mark> {
    let set = marks
        .iter()
        .filter(|(_, change)| *change == FlagChange::Add);
    set.map(|&(keyword, _)| (keyword, FlagChange::Remove))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::super::action::ComposeAction;
    use super::super::tests::{app, press, settings, settle, spec_of};
    use super::*;
    use crate::app::compose::Drafting;
    use crate::app::notice::Notice;
    use crate::mail::Keyword;
    use crate::ui::status::Status;

    /// How many errands wait to go out.
    fn waiting(app: &App) -> usize {
        let errands = app.outbox.errands.iter();
        errands
            .filter(|errand| errand.state == State::Waiting)
            .count()
    }

    /// How many messages the archive holds, asked of the backend.
    fn archived(app: &mut App) -> usize {
        app.sidebar.select_named("Archive");
        app.open_mailbox();
        settle(app);
        app.list.len()
    }

    /// The app on the same accounts after this run ended without a goodbye.
    fn crash(app: App) -> App {
        let spec = spec_of(&app);
        drop(app);
        let mut app = App::new(&spec, settings(), None);
        settle(&mut app);
        app
    }

    #[test]
    fn undoing_an_archive_puts_the_batch_back_before_the_backend_hears_of_it() {
        let (_dir, mut app) = app();
        let before = app.list.len();

        press(&mut app, "xxa");
        let held = (app.list.len(), waiting(&app));
        press(&mut app, "u");

        assert_eq!(held, (before - 2, 1));
        assert_eq!((app.list.len(), waiting(&app)), (before, 0));
        assert_eq!(archived(&mut app), 2);
    }

    #[test]
    fn an_archive_after_another_went_out_moves_its_own_messages() {
        let (_dir, mut app) = app();
        let before = archived(&mut app);
        app.sidebar.select_named("INBOX");
        app.open_mailbox();
        settle(&mut app);

        for _ in 0..2 {
            press(&mut app, "a");
            app.send_waiting();
            settle(&mut app);
        }

        assert_eq!(archived(&mut app), before + 2);
    }

    #[test]
    fn undoing_an_archive_that_went_out_moves_it_back_and_selects_it() {
        let (_dir, mut app) = app();
        let selected = |app: &App| app.list.current().and_then(|e| e.message_id.clone());
        let (before, first) = (app.list.len(), selected(&app));

        press(&mut app, "a");
        app.send_waiting();
        settle(&mut app);
        press(&mut app, "u");

        assert_eq!((app.list.len(), selected(&app)), (before, first));
        let notice = app.notice.as_ref().map(Notice::status);
        assert!(matches!(notice, Some(Status::Info("Put back 1 message"))));
        assert_eq!(archived(&mut app), 2);
    }

    #[test]
    fn undoing_a_report_clears_what_it_set_and_claims_nothing_new() {
        let marks = [
            (Keyword::Junk, FlagChange::Add),
            (Keyword::NotJunk, FlagChange::Remove),
        ];

        assert_eq!(unmark(&marks), [(Keyword::Junk, FlagChange::Remove)]);
    }

    #[test]
    fn quitting_sends_what_still_waits() {
        let (_dir, mut app) = app();

        press(&mut app, "a");
        app.finish_writes();

        assert_eq!((waiting(&app), archived(&mut app)), (0, 3));
    }

    #[test]
    fn a_move_lost_to_a_crash_is_finished_by_the_next_run() {
        let (_dir, mut app) = app();
        let before = app.list.len();
        press(&mut app, "a");

        let mut app = crash(app);

        assert_eq!(app.list.len(), before - 1);
        assert_eq!(archived(&mut app), 3);
    }

    #[test]
    fn a_draft_that_never_went_out_waits_again_after_a_crash() {
        let (_dir, mut app) = app();
        app.compose(ComposeAction::New);
        settle(&mut app);
        let draft = app.drafting.composer().expect("a draft").draft.clone();
        app.send_soon(Box::new(draft));

        let app = crash(app);

        assert_eq!(waiting(&app), 1);
    }

    #[test]
    fn a_draft_for_later_outlives_quitting_and_can_be_taken_back() {
        let (_dir, mut app) = app();
        app.compose(ComposeAction::New);
        settle(&mut app);
        let draft = app.drafting.composer().expect("a draft").draft.clone();
        app.drafting = Drafting::default();
        app.send_later(
            Box::new(draft),
            Timestamp::now() + SignedDuration::from_hours(48),
        );
        app.finish_writes();

        let mut app = crash(app);
        let (id, ..) = app.outbox.scheduled()[0];
        app.undo_errand(id);

        assert!(app.drafting.is_open());
        assert_eq!(app.outbox.scheduled().len(), 0);
    }

    #[test]
    fn undoing_a_flag_restores_only_what_changed() {
        let (_dir, mut app) = app();
        let flagged = |app: &App| {
            let current = app.list.current().expect("a message");
            current.has(Keyword::Flagged)
        };

        press(&mut app, "f");
        let after = flagged(&app);
        press(&mut app, "u");

        assert_eq!((after, flagged(&app)), (true, false));
    }

    #[test]
    fn a_send_that_fails_opens_its_draft_again() {
        let (_dir, mut app) = app();
        app.compose(ComposeAction::New);
        settle(&mut app);
        let draft = app.drafting.composer().expect("a draft").draft.clone();
        app.drafting = Drafting::default();

        app.send_soon(Box::new(draft));
        app.send_waiting();
        settle(&mut app);

        assert!(app.drafting.is_open(), "sent to nobody, so it failed");
    }
}
