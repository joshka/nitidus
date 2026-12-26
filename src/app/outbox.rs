//! Moves, deletes and sends on their way out, and taking them back.
//!
//! Each leaves the screen at once but waits a few seconds before it goes to the backend, so undoing
//! it then costs nothing. It is written to the journal first: if nitidus dies, the next run
//! finishes it. Undoing a move that already went out finds the messages again where they went, by
//! `Message-ID`, because a backend may give a moved message a new id.

use jiff::{SignedDuration, Timestamp};

use super::overlay::Overlay;
use super::triage::plural;
use super::{App, Awaiting};
use crate::mail::{Draft, Envelope, FlagChange, Role, Selection, Submit, Transfer};
use crate::model::{Change, EffectId};
use crate::store::{Entry, Errand};
use crate::ui::composer::Composer;
use crate::ui::dates;
use crate::ui::overlay::Picker;
use crate::worker::{BringBack, FlagUpdate, Request, Ticket};

/// The most steps undo goes back.
const MAX_HISTORY: usize = 50;

/// What is on its way out, and what can be undone.
#[derive(Default)]
pub struct Outbox {
    /// Errands of this run, oldest first, kept a while after they are done to be undone.
    errands: Vec<Outgoing>,

    /// What undo takes back, newest last.
    history: Vec<Undo>,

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
            Self::Flag(_) | Self::Snooze(_) => Vec::new(),
        }
    }
}

impl Outbox {
    /// Remembers a step to undo, forgetting the oldest beyond [`MAX_HISTORY`].
    pub fn remember(&mut self, step: Undo) {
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

    /// The errand numbered `id`.
    fn get_mut(&mut self, id: i64) -> Option<&mut Outgoing> {
        self.errands.iter_mut().find(|errand| errand.id == id)
    }

    /// The drafts waiting to be sent, with their numbers and times, soonest first.
    pub fn scheduled(&self) -> Vec<(i64, &Draft, Timestamp)> {
        let mut waiting: Vec<_> = self
            .errands
            .iter()
            .filter(|errand| errand.state == State::Waiting)
            .filter_map(|errand| match &errand.errand {
                Errand::Send(draft) => Some((errand.id, &**draft, errand.due)),
                Errand::Move { .. } | Errand::Delete { .. } => None,
            })
            .collect();
        waiting.sort_by_key(|&(.., due)| due);
        waiting
    }
}
impl App {
    /// How long an errand waits before it goes out.
    pub(super) fn grace(&self) -> SignedDuration {
        SignedDuration::from_secs(i64::from(self.settings.undo.seconds))
    }

    /// Moves `selection` to the mailbox `to`, saying `said` of it.
    pub(super) fn send_move(&mut self, selection: &Selection, to: String, said: &str) {
        let envelopes = self.list.envelopes_among(&selection.ids);
        let errand = Errand::Move {
            message_ids: message_ids(&envelopes),
            transfer: Transfer {
                from: selection.clone(),
                to,
            },
        };
        self.take_off_screen(errand, selection, said);
    }

    /// Deletes `selection`.
    pub(super) fn send_delete(&mut self, selection: &Selection) {
        let envelopes = self.list.envelopes_among(&selection.ids);
        let errand = Errand::Delete {
            message_ids: message_ids(&envelopes),
            selection: selection.clone(),
        };
        self.take_off_screen(errand, selection, "Deleted");
    }

    /// Queues an errand that takes `selection` out of the list.
    fn take_off_screen(&mut self, errand: Errand, selection: &Selection, said: &str) {
        let count = selection.ids.len();
        let (mailbox, ids) = (selection.mailbox.clone(), selection.ids.clone());
        let effect = self.boxes.change(mailbox, ids, Change::Leave);
        let due = Timestamp::now() + self.grace();
        self.queue(errand, Some(effect), due);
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

    /// Sends `draft` at `due`, or when nitidus next runs after that.
    pub(super) fn send_later(&mut self, draft: Box<Draft>, due: Timestamp) {
        self.queue(Errand::Send(draft), None, due);
        let when = dates::moment(due);
        self.info(format!("Will send {when}, while nitidus is running"));
    }

    /// Lists the drafts waiting to be sent; picking one stops it and opens it again.
    pub(super) fn pick_scheduled(&mut self) {
        let scheduled = self.outbox.scheduled().into_iter();
        let items: Vec<_> = scheduled
            .map(|(id, draft, due)| {
                let when = dates::moment(due);
                (format!("{when:<17}{}", draft.subject), id)
            })
            .collect();
        if items.is_empty() {
            self.info("Nothing is waiting to be sent");
        } else {
            let picker = Picker::new("Waiting to be sent · enter reopens", items);
            self.overlay = Some(Overlay::Scheduled(picker));
        }
    }

    /// Queues an errand that undo takes back.
    fn queue(&mut self, errand: Errand, effect: Option<EffectId>, due: Timestamp) {
        let id = self.add_errand(errand, effect, due);
        self.outbox.remember(Undo::Errand(id));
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
        });
        id
    }

    /// Sends the errands whose wait is over.
    pub(super) fn send_due(&mut self) {
        self.send_until(Timestamp::now());
    }

    /// Sends every errand but those scheduled for later, which stay in the journal.
    pub(super) fn send_waiting(&mut self) {
        self.send_until(Timestamp::now() + self.grace());
    }

    /// Sends the errands due by `then`, oldest first.
    fn send_until(&mut self, then: Timestamp) {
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
    }

    /// Hands one errand to the backend, noting so first: once it might have been done, it must not
    /// be done again.
    fn send_errand(&mut self, id: i64) {
        let noted = self.boxes.store.journal_sent(id);
        self.boxes.settle(noted);
        let Some(outgoing) = self.outbox.get_mut(id) else {
            return;
        };
        outgoing.state = State::Sent;
        let (doing, request) = match outgoing.errand.clone() {
            Errand::Move { transfer, .. } => ("Moving", Request::Move(transfer)),
            Errand::Delete { selection, .. } => ("Deleting", Request::Delete(selection)),
            Errand::Send(draft) => ("Sending", Request::Submit(draft, Submit::Send)),
        };
        let ticket = self.track(doing, request);
        self.awaiting.insert(ticket, Awaiting::Errand(id));
    }

    /// An errand was done: cross it out, and answer the draft it sent, if it was a send.
    pub(super) fn errand_done(
        &mut self,
        id: i64,
        receipt: &crate::mail::Receipt,
    ) -> Option<Box<Draft>> {
        let crossed_out = self.boxes.store.journal_done(id);
        self.boxes.settle(crossed_out);
        let latest = self.latest;
        let outgoing = self.outbox.get_mut(id)?;
        outgoing.state = State::Done;
        let (effect, errand) = (outgoing.effect, outgoing.errand.clone());
        if let Some(effect) = effect {
            self.boxes.confirm(effect, latest, receipt);
        }
        match errand {
            Errand::Send(draft) => Some(draft),
            Errand::Move { transfer, .. } => {
                self.check_mailbox(transfer.to);
                None
            }
            Errand::Delete { .. } => None,
        }
    }

    /// An errand failed: put the screen back as it was, and a draft back in the composer.
    pub(super) fn errand_failed(&mut self, id: i64) {
        let crossed_out = self.boxes.store.journal_done(id);
        self.boxes.settle(crossed_out);
        let errands = &mut self.outbox.errands;
        let Some(index) = errands.iter().position(|errand| errand.id == id) else {
            return;
        };
        let outgoing = errands.remove(index);
        if let Some(effect) = outgoing.effect {
            self.boxes.forget(effect);
            self.show_list();
        }
        if let Errand::Send(draft) = outgoing.errand {
            self.draft_not_sent(draft);
        }
    }

    /// A send failed: open its draft again, or save it when quitting or another draft is open.
    fn draft_not_sent(&mut self, draft: Box<Draft>) {
        if self.quit || self.drafting.is_open() {
            self.request("Saving draft", Request::Submit(draft, Submit::SaveDraft));
        } else {
            self.drafting.reopen(Composer::new(*draft));
            self.keep_draft();
        }
    }

    /// Takes back the last thing done.
    pub(super) fn undo(&mut self) {
        match self.outbox.history.pop() {
            None => self.info("Nothing to undo"),
            Some(step) => self.take_back(step),
        }
    }

    /// Takes back one step.
    fn take_back(&mut self, step: Undo) {
        match step {
            Undo::Flag(update) => self.reverse_flag(update),
            Undo::Snooze(before) => self.reverse_snooze(before),
            Undo::Errand(id) => self.undo_errand(id),
            Undo::Several(steps) => steps
                .into_iter()
                .rev()
                .for_each(|step| self.take_back(step)),
        }
    }

    /// Takes an errand back: forgets one still waiting, brings back what one already moved.
    pub(super) fn undo_errand(&mut self, id: i64) {
        let errands = &mut self.outbox.errands;
        let Some(index) = errands.iter().position(|errand| errand.id == id) else {
            self.info("Nothing to undo");
            return;
        };
        let outgoing = errands.remove(index);
        if outgoing.state == State::Waiting {
            self.forget_errand(outgoing);
        } else {
            self.bring_back(outgoing.errand);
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
        }
    }

    /// Shows messages again that a forgotten errand had taken out of the list.
    fn put_back(&mut self, selection: &Selection) {
        self.show_list();
        if let Some(first) = selection.ids.first() {
            self.list.select(first);
        }
        self.open_current();
        let count = selection.ids.len();
        self.info(format!("Put back {count} message{}", plural(count)));
    }

    /// Asks the backend to move messages back from where an errand took them.
    fn bring_back(&mut self, errand: Errand) {
        match self.way_back(errand) {
            Ok(back) => {
                self.outbox.returning.extend(back.message_ids.clone());
                self.request("Undoing", Request::BringBack(back));
            }
            Err(why) => self.error(why),
        }
    }

    /// How to reverse an errand the backend has done, or why it can't be.
    fn way_back(&self, errand: Errand) -> Result<BringBack, &'static str> {
        let (went_to, from, message_ids) = match errand {
            Errand::Send(_) => return Err("Already sent"),
            Errand::Move {
                transfer,
                message_ids,
            } => (Some(transfer.to), transfer.from, message_ids),
            Errand::Delete {
                selection,
                message_ids,
            } => {
                let trash = self.sidebar.find(Role::Trash);
                (trash.map(|trash| trash.id.clone()), selection, message_ids)
            }
        };
        went_to
            .filter(|to| *to != from.mailbox && !message_ids.is_empty())
            .map(|went_to| BringBack {
                from: went_to,
                message_ids,
                to: from.mailbox,
            })
            .ok_or("Too late to undo: the messages can't be found again")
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

    /// Finishes what a run that ended early left in the journal.
    pub(super) fn finish_left_over(&mut self) {
        let left = self.boxes.store.take_over();
        let entries = self.boxes.settle(left).unwrap_or_default();
        for entry in entries {
            match (&entry.errand, entry.sent) {
                (Errand::Send(_), false) => self.send_left_over(entry),
                (Errand::Send(_), true) => self.save_unsure(entry),
                (Errand::Move { .. } | Errand::Delete { .. }, _) => self.finish(entry),
            }
        }
    }

    /// A draft that never went out is queued again, with the usual time to take it back.
    fn send_left_over(&mut self, entry: Entry) {
        let soonest = Timestamp::now() + self.grace();
        if entry.due <= soonest {
            self.info("Sending a message left from last time · u to undo");
        }
        self.outbox.errands.push(Outgoing {
            id: entry.id,
            errand: entry.errand,
            effect: None,
            due: entry.due.max(soonest),
            state: State::Waiting,
        });
        self.outbox.remember(Undo::Errand(entry.id));
    }

    /// A draft that may or may not have gone out is saved, never sent again.
    fn save_unsure(&mut self, entry: Entry) {
        self.error("A message may not have been sent last time; it is in Drafts");
        self.finish(entry);
    }

    /// Has the backend finish an entry, finding its messages again by `Message-ID`.
    fn finish(&mut self, entry: Entry) {
        let request = Request::Finish(Box::new(entry.errand));
        let ticket: Ticket = self.track("Finishing up", request);
        self.awaiting.insert(ticket, Awaiting::LeftOver(entry.id));
    }
}

/// The `Message-ID`s of `envelopes`, leaving out those without one.
fn message_ids(envelopes: &[Envelope]) -> Vec<String> {
    let ids = envelopes
        .iter()
        .filter_map(|envelope| envelope.message_id.clone());
    ids.collect()
}

#[cfg(test)]
mod tests {
    use super::super::action::ComposeAction;
    use super::super::tests::{app, press, settings, settle, spec};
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
        let spec = spec(app.config[0].clone());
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
