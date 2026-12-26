//! Triage on the marked messages, else the selected one: flags, archive, delete, move and copy.
//! The list changes at once; the worker confirms, and a failure puts it back.

use super::App;
use super::action::Triage;
use super::outbox::Undo;
use super::overlay::{ConfirmFor, Overlay, PickFor};
use crate::mail::{FlagChange, FlagUpdate, Keyword, Role, Selection};
use crate::ui::overlay::{Confirm, Picker};

impl App {
    /// Performs a triage action.
    pub(super) fn triage(&mut self, action: Triage) {
        match action {
            Triage::ToggleSeen => self.toggle_keyword(Keyword::Seen),
            Triage::MarkRead => self.set_keyword(Keyword::Seen, FlagChange::Add),
            Triage::MarkUnread => self.set_keyword(Keyword::Seen, FlagChange::Remove),
            Triage::ToggleFlag => self.toggle_keyword(Keyword::Flagged),
            Triage::Archive => self.archive(),
            Triage::Delete => self.delete_or_confirm(),
            Triage::Spam if self.in_role(Role::Junk) => self.not_spam(),
            Triage::Spam => self.report_spam(),
            Triage::Later => self.wake_or_pick(),
            Triage::MakeRule => self.make_rule(),
            Triage::RunRules => self.confirm_rules(),
            Triage::MoveTo => self.pick_destination(PickFor::MoveTo),
            Triage::Label => self.ask_for_labels(),
            Triage::CopyTo => self.pick_destination(PickFor::CopyTo),
        }
    }

    /// The messages triage acts on by mailbox, none when the list is empty.
    fn selections(&self) -> Vec<Selection> {
        self.selections_of(&self.list.targets())
    }

    /// Sets `keyword` on the selection, or clears it when every message already has it.
    fn toggle_keyword(&mut self, keyword: Keyword) {
        let change = if self.list.all_have(&self.list.targets(), keyword) {
            FlagChange::Remove
        } else {
            FlagChange::Add
        };
        self.set_keyword(keyword, change);
    }

    /// Sets or clears `keyword` on the selection, unless every message is that way already.
    fn set_keyword(&mut self, keyword: Keyword, change: FlagChange) {
        let targets = self.list.targets();
        let changing = self.list.without(&targets, keyword, change);
        if keyword == Keyword::Seen && !targets.is_empty() {
            self.leave_seen_alone();
        }
        if changing.is_empty() {
            return;
        }
        let update = |selection, change| FlagUpdate {
            selection,
            keyword,
            change,
        };
        let opposite = match change {
            FlagChange::Add => FlagChange::Remove,
            FlagChange::Remove => FlagChange::Add,
        };
        let reverse = self.selections_of(&changing).into_iter();
        let reverse = reverse.map(|selection| Undo::Flag(update(selection, opposite)));
        self.outbox.remember(Undo::Several(reverse.collect()));
        for selection in self.selections_of(&targets) {
            self.send_flag(update(selection, change));
        }
    }

    /// Moves the selection to the archive mailbox.
    fn archive(&mut self) {
        match self
            .sidebar
            .find(Role::Archive)
            .map(|mailbox| mailbox.id.clone())
        {
            None => self.error("No archive mailbox"),
            Some(archive) => self.move_to(&archive),
        }
    }

    /// Moves the selection to the junk mailbox and marks it as spam, for the server to learn from.
    fn report_spam(&mut self) {
        let Some(junk) = self.sidebar.find(Role::Junk).map(|junk| junk.id.clone()) else {
            self.error("No spam mailbox");
            return;
        };
        self.judge(&junk, Keyword::Junk, Keyword::NotJunk, "Reported as spam:");
    }

    /// Moves the selection from the junk mailbox to the inbox and marks it as wanted.
    fn not_spam(&mut self) {
        let inbox = self.sidebar.find(Role::Inbox).map(|inbox| inbox.id.clone());
        if let Some(inbox) = inbox.filter(|_| self.in_role(Role::Junk)) {
            self.judge(&inbox, Keyword::NotJunk, Keyword::Junk, "Not spam:");
        }
    }

    /// Moves the selection to `to`, setting the keyword `is` and clearing its opposite `isnt`.
    fn judge(&mut self, to: &str, is: Keyword, isnt: Keyword, said: &str) {
        let marks = [(is, FlagChange::Add), (isnt, FlagChange::Remove)];
        self.send_move(self.selections(), to, &marks, said);
    }

    /// Deletes the selection, asking first inside the trash, where it is for good.
    fn delete_or_confirm(&mut self) {
        let selections = self.selections();
        if !self.in_role(Role::Trash) {
            self.send_delete(selections);
            return;
        }
        let count = self.list.targets().len();
        if count == 0 {
            return;
        }
        let question = format!("Delete {count} message{} for good?", plural(count));
        self.overlay = Some(Overlay::Confirm(
            Confirm::new(question),
            ConfirmFor::DeleteForever(selections),
        ));
    }

    /// Asks which mailbox the selection goes to.
    fn pick_destination(&mut self, purpose: PickFor) {
        let selections = self.selections();
        let count = self.list.targets().len();
        if count == 0 {
            return;
        }
        let verb = if purpose == PickFor::MoveTo {
            "Move"
        } else {
            "Copy"
        };
        let title = format!("{verb} {count} message{} to…", plural(count));
        // Where all of them are already is no place to go.
        let here = |id: &str| selections.iter().all(|selection| selection.mailbox == id);
        let others = self.sidebar.mailboxes().iter();
        let items = others
            .filter(|mailbox| !here(&mailbox.id))
            .map(|mailbox| (mailbox.label().to_owned(), mailbox.id.clone()))
            .collect();
        self.overlay = Some(Overlay::Picker(Picker::new(title, items), purpose));
    }

    /// Moves the selection to the mailbox with id `to`.
    pub(super) fn move_to(&mut self, to: &str) {
        let archiving = self
            .sidebar
            .find(Role::Archive)
            .is_some_and(|archive| archive.id == to);
        let said = if archiving { "Archived" } else { "Moved" };
        self.send_move(self.selections(), to, &[], said);
    }

    /// Copies the selection to the mailbox with id `to`.
    pub(super) fn copy_to(&mut self, to: &str) {
        self.send_copy(self.selections(), to);
        self.list.clear_marks();
    }
}

/// The plural suffix for `count` messages.
pub(super) fn plural(count: usize) -> &'static str {
    if count == 1 { "" } else { "s" }
}

#[cfg(test)]
mod tests {
    use jiff::Timestamp;

    use super::super::tests::{app, press, settle};
    use crate::app::App;

    /// Opens the mailbox called `name` and answers how many messages it has.
    fn open(app: &mut App, name: &str) -> usize {
        app.sidebar.select_named(name);
        app.open_mailbox();
        settle(app);
        app.list.len()
    }

    #[test]
    fn spam_goes_to_the_junk_mailbox_and_back() {
        let (_dir, mut app) = app();
        let before = app.list.len();

        press(&mut app, "!");
        app.send_waiting();
        settle(&mut app);
        assert_eq!((app.list.len(), open(&mut app, "Spam")), (before - 1, 2));

        press(&mut app, "!");
        app.send_waiting();
        settle(&mut app);
        assert_eq!((app.list.len(), open(&mut app, "Inbox")), (1, before));
    }

    #[test]
    fn undoing_a_report_that_went_out_brings_the_message_back() {
        let (_dir, mut app) = app();
        let before = app.list.len();

        press(&mut app, "!");
        app.send_waiting();
        settle(&mut app);
        press(&mut app, "u");

        assert_eq!((app.list.len(), open(&mut app, "Spam")), (before, 1));
    }

    #[test]
    fn only_mail_in_the_junk_mailbox_can_be_cleared() {
        let (_dir, mut app) = app();
        let before = app.list.len();

        app.not_spam();

        let leaving = app.outbox.waiting_until(Timestamp::MAX);
        assert_eq!((app.list.len(), leaving), (before, 0));
    }
}
