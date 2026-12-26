//! Triage on the marked messages, else the selected one: flags, archive, delete, move and copy.
//! The list changes at once; the worker confirms, and a failure puts it back.

use super::App;
use super::action::Triage;
use super::outbox::Undo;
use super::overlay::{ConfirmFor, Overlay, PickFor};
use crate::mail::{FlagChange, Keyword, Role, Selection, Transfer};
use crate::ui::overlay::{Confirm, Picker};
use crate::worker::{FlagUpdate, Request};

impl App {
    /// Performs a triage action.
    pub(super) fn triage(&mut self, action: Triage) {
        match action {
            Triage::ToggleSeen => self.toggle_keyword(Keyword::Seen),
            Triage::ToggleFlag => self.toggle_keyword(Keyword::Flagged),
            Triage::Archive => self.archive(),
            Triage::Delete => self.delete_or_confirm(),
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
        let (change, opposite) = if self.list.all_have(&selection.ids, keyword) {
            (FlagChange::Remove, FlagChange::Add)
        } else {
            (FlagChange::Add, FlagChange::Remove)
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
        let reverse = update(changing, opposite);
        if keyword == Keyword::Seen {
            self.leave_seen_alone();
        }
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
        self.request("Copying", Request::Copy(Transfer { from, to }));
    }
}

/// The plural suffix for `count` messages.
pub(super) fn plural(count: usize) -> &'static str {
    if count == 1 { "" } else { "s" }
}
