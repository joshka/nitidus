//! Triage on the marked messages, else the selected one: flags, archive, delete, move and copy.
//! The list changes at once; the worker confirms, and a failure puts it back.

use super::App;
use super::action::Triage;
use super::outbox::Undo;
use super::overlay::{ConfirmFor, Overlay, PickFor};
use crate::mail::{FlagChange, FlagUpdate, Keyword, Role, Selection, Transfer};
use crate::ui::overlay::{Confirm, Picker};
use crate::worker::Request;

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
            Triage::CopyTo => self.pick_destination(PickFor::CopyTo),
        }
    }

    /// The messages triage acts on, `None` when the list is empty.
    fn selection(&self) -> Option<Selection> {
        let ids = self.list.targets();
        (!ids.is_empty()).then(|| Selection {
            mailbox: self.mailbox(),
            ids,
        })
    }

    /// Sets `keyword` on the selection, or clears it when every message already has it.
    fn toggle_keyword(&mut self, keyword: Keyword) {
        let Some(selection) = self.selection() else {
            return;
        };
        let change = if self.list.all_have(&selection.ids, keyword) {
            FlagChange::Remove
        } else {
            FlagChange::Add
        };
        self.set_keyword(keyword, change);
    }

    /// Sets or clears `keyword` on the selection, unless every message is that way already.
    fn set_keyword(&mut self, keyword: Keyword, change: FlagChange) {
        let Some(selection) = self.selection() else {
            return;
        };
        let opposite = match change {
            FlagChange::Add => FlagChange::Remove,
            FlagChange::Remove => FlagChange::Add,
        };
        let update = |ids, change| FlagUpdate {
            selection: Selection {
                mailbox: selection.mailbox.clone(),
                ids,
            },
            keyword,
            change,
        };
        let changing = self.list.without(&selection.ids, keyword, change);
        if keyword == Keyword::Seen {
            self.leave_seen_alone();
        }
        if changing.is_empty() {
            return;
        }
        let reverse = update(changing, opposite);
        self.outbox.remember(Undo::Flag(reverse));
        self.send_flag(update(selection.ids.clone(), change));
    }

    /// Moves the selection to the archive mailbox.
    fn archive(&mut self) {
        match self
            .sidebar
            .find(Role::Archive)
            .map(|mailbox| mailbox.id.clone())
        {
            None => self.error("No archive mailbox"),
            Some(archive) if archive == self.mailbox() => {}
            Some(archive) => self.move_to(archive),
        }
    }

    /// Moves the selection to the junk mailbox and marks it as spam, for the server to learn from.
    fn report_spam(&mut self) {
        let Some(junk) = self.sidebar.find(Role::Junk).map(|junk| junk.id.clone()) else {
            self.error("No spam mailbox");
            return;
        };
        if junk != self.mailbox() {
            self.judge(junk, Keyword::Junk, Keyword::NotJunk, "Reported as spam:");
        }
    }

    /// Moves the selection from the junk mailbox to the inbox and marks it as wanted.
    fn not_spam(&mut self) {
        let inbox = self.sidebar.find(Role::Inbox).map(|inbox| inbox.id.clone());
        if let Some(inbox) = inbox.filter(|_| self.in_role(Role::Junk)) {
            self.judge(inbox, Keyword::NotJunk, Keyword::Junk, "Not spam:");
        }
    }

    /// Moves the selection to `to`, setting the keyword `is` and clearing its opposite `isnt`.
    fn judge(&mut self, to: String, is: Keyword, isnt: Keyword, said: &str) {
        let Some(from) = self.selection() else { return };
        let marks = vec![(is, FlagChange::Add), (isnt, FlagChange::Remove)];
        self.send_transfer(Transfer { from, to, marks }, said);
    }

    /// Deletes the selection, asking first inside the trash, where it is for good.
    fn delete_or_confirm(&mut self) {
        let Some(selection) = self.selection() else {
            return;
        };
        if !self.in_role(Role::Trash) {
            self.send_delete(&selection);
            return;
        }
        let count = selection.ids.len();
        let question = format!("Delete {count} message{} for good?", plural(count));
        self.overlay = Some(Overlay::Confirm(
            Confirm::new(question),
            ConfirmFor::DeleteForever(selection),
        ));
    }

    /// Asks which mailbox the selection goes to.
    fn pick_destination(&mut self, purpose: PickFor) {
        let Some(selection) = self.selection() else {
            return;
        };
        let verb = if purpose == PickFor::MoveTo {
            "Move"
        } else {
            "Copy"
        };
        let count = selection.ids.len();
        let title = format!("{verb} {count} message{} to…", plural(count));
        let others = self
            .sidebar
            .mailboxes()
            .iter()
            .filter(|mailbox| mailbox.id != selection.mailbox);
        let items = others
            .map(|mailbox| (mailbox.label().to_owned(), mailbox.id.clone()))
            .collect();
        self.overlay = Some(Overlay::Picker(Picker::new(title, items), purpose));
    }

    /// Moves the selection to the mailbox with id `to`.
    pub(super) fn move_to(&mut self, to: String) {
        let Some(from) = self.selection() else { return };
        let archiving = self
            .sidebar
            .find(Role::Archive)
            .is_some_and(|archive| archive.id == to);
        let said = if archiving { "Archived" } else { "Moved" };
        self.send_move(&from, to, said);
    }

    /// Copies the selection to the mailbox with id `to`.
    pub(super) fn copy_to(&mut self, to: String) {
        let Some(from) = self.selection() else { return };
        self.list.clear_marks();
        self.request(
            "Copying",
            Request::Copy(Transfer {
                from,
                to,
                marks: Vec::new(),
            }),
        );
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
