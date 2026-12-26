//! Doing again what undo took back, until something else is done.
//!
//! Messages brought back may have other ids than before, and are listed again only a moment after
//! undo asks for them, so they are found by `Message-ID` first.

use jiff::Timestamp;

use super::Undo;
use crate::app::App;
use crate::mail::{FlagUpdate, Labeling, Selection};
use crate::model::Change;
use crate::store::Errand;

/// One step redo does again.
pub enum Redo {
    /// An errand that never went out: its messages are still who they were.
    Forgotten(Errand),

    /// An errand that went out, whose messages were brought back.
    BroughtBack(Errand),

    /// A flag change.
    Flag(FlagUpdate),

    /// A label put on or taken off.
    Label(Labeling),

    /// Several steps done as one.
    Several(Vec<Self>),

    /// Messages, and until when each is hidden, if it is.
    Snooze(Vec<(String, Option<Timestamp>)>),
}

impl App {
    /// Does again what was last undone.
    pub(in crate::app) fn redo(&mut self) {
        let Some(mut step) = self.outbox.undone.pop() else {
            self.info("Nothing to redo");
            return;
        };
        if !self.find_again(&mut step) {
            self.outbox.undone.push(step);
            self.error("The messages aren't back yet; try again in a moment");
            return;
        }
        let undo = self.do_again(step);
        self.outbox.push_history(undo);
        self.show_list();
        self.info("Done again · u to undo");
    }

    /// Gives `step` the ids its messages have now, answering whether all of them are there.
    fn find_again(&mut self, step: &mut Redo) -> bool {
        match step {
            Redo::BroughtBack(errand) => {
                let Some((selection, message_ids)) = errand.moving_mut() else {
                    return false;
                };
                selection.ids = self.boxes.ids_of(&selection.mailbox, message_ids);
                selection.ids.len() >= message_ids.len()
            }
            Redo::Several(steps) => steps.iter_mut().all(|step| self.find_again(step)),
            Redo::Forgotten(_) | Redo::Flag(_) | Redo::Label(_) | Redo::Snooze(_) => true,
        }
    }

    /// Does one step again, answering what undoes it.
    fn do_again(&mut self, step: Redo) -> Undo {
        match step {
            Redo::Forgotten(errand) | Redo::BroughtBack(errand) => {
                let leaving = errand.leaving().cloned();
                let effect = leaving.map(|Selection { mailbox, ids }| {
                    self.boxes.change(mailbox, ids, Change::Leave)
                });
                let due = Timestamp::now() + self.grace();
                Undo::Errand(self.add_errand(errand, effect, due))
            }
            Redo::Flag(update) => {
                let undo = Undo::Flag(update.reversed());
                self.send_flag(update);
                undo
            }
            Redo::Label(labeling) => {
                let undo = Undo::Label(labeling.reversed());
                self.send_labeling(labeling);
                undo
            }
            Redo::Snooze(until) => Undo::Snooze(self.set_snoozes(until)),
            Redo::Several(steps) => {
                Undo::Several(steps.into_iter().map(|step| self.do_again(step)).collect())
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use jiff::SignedDuration;

    use super::*;
    use crate::app::notice::Notice;
    use crate::app::tests::{app, press, settle};
    use crate::mail::Keyword;
    use crate::ui::status::Status;

    #[test]
    fn an_archive_undone_before_it_went_out_is_done_again_and_undone_again() {
        let (_dir, mut app) = app();
        let before = app.list.len();
        let mut seen = Vec::new();

        for key in ["xxa", "u", "&", "u"] {
            press(&mut app, key);
            seen.push(app.list.len());
        }

        assert_eq!(seen, [before - 2, before, before - 2, before]);
    }

    #[test]
    fn an_archive_brought_back_is_done_again_on_the_backend() {
        let (_dir, mut app) = app();
        let before = app.list.len();

        press(&mut app, "a");
        app.send_waiting();
        settle(&mut app);
        press(&mut app, "u");
        let back = app.list.len();
        press(&mut app, "&");
        app.send_waiting();
        settle(&mut app);

        assert_eq!((back, app.list.len()), (before, before - 1));
        app.sidebar.select_named("Archive");
        app.open_mailbox();
        settle(&mut app);
        assert_eq!(app.list.len(), 3);
    }

    #[test]
    fn a_flag_is_set_again() {
        let (_dir, mut app) = app();

        press(&mut app, "fu&");

        let current = app.list.current().expect("a message");
        assert!(current.has(Keyword::Flagged));
    }

    #[test]
    fn a_message_is_hidden_again() {
        let (_dir, mut app) = app();
        let before = app.list.len();
        app.snooze(Timestamp::now() + SignedDuration::from_hours(3));

        press(&mut app, "u");
        let shown = app.list.len();
        press(&mut app, "&");

        assert_eq!((shown, app.list.len()), (before, before - 1));
    }

    #[test]
    fn doing_something_else_leaves_nothing_to_redo() {
        let (_dir, mut app) = app();

        press(&mut app, "aufa");
        press(&mut app, "&");

        let notice = app.notice.as_ref().map(Notice::status);
        assert!(matches!(notice, Some(Status::Info("Nothing to redo"))));
    }
}
