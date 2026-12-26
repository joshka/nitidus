//! Managing mailboxes and switching accounts.

use super::App;
use super::action::MailboxAction;
use super::overlay::{ConfirmFor, Overlay, PickFor, PromptFor};
use crate::mail::Accounts;
use crate::ui::overlay::{Confirm, Picker, Prompt};
use crate::ui::sidebar::Sidebar;
use crate::worker::{AccountSpec, MailboxRename, Request};

impl App {
    /// Performs a mailbox action from the sidebar.
    pub(super) fn mailbox_action(&mut self, action: MailboxAction) {
        match action {
            MailboxAction::Create => self.prompt_new_mailbox(),
            MailboxAction::Rename => self.prompt_rename(),
            MailboxAction::Delete => self.confirm_delete_mailbox(),
        }
    }

    /// Asks for the new mailbox's name.
    fn prompt_new_mailbox(&mut self) {
        let prompt = Prompt::new("New mailbox", "", "Name of the mailbox to create");
        self.overlay = Some(Overlay::Prompt(prompt, PromptFor::CreateMailbox));
    }

    /// Asks for the open mailbox's new name.
    fn prompt_rename(&mut self) {
        let Some(mailbox) = self.sidebar.current() else {
            return;
        };
        let prompt = Prompt::new(
            format!("Rename {}", mailbox.name),
            mailbox.name.clone(),
            "New name",
        );
        self.overlay = Some(Overlay::Prompt(
            prompt,
            PromptFor::RenameMailbox(mailbox.id.clone()),
        ));
    }

    /// Asks before deleting the open mailbox.
    fn confirm_delete_mailbox(&mut self) {
        let Some(mailbox) = self.sidebar.current() else {
            return;
        };
        let confirm = Confirm::new(format!(
            "Delete mailbox {} and everything in it?",
            mailbox.name
        ));
        self.overlay = Some(Overlay::Confirm(
            confirm,
            ConfirmFor::DeleteMailbox(mailbox.id.clone()),
        ));
    }

    /// Creates a mailbox named `name`.
    pub(super) fn create_mailbox(&mut self, name: String) {
        if !name.is_empty() {
            self.request("Creating mailbox", Request::CreateMailbox(name));
        }
    }

    /// Renames the mailbox with id `mailbox` to `name`.
    pub(super) fn rename_mailbox(&mut self, mailbox: String, name: String) {
        if !name.is_empty() {
            self.request(
                "Renaming mailbox",
                Request::RenameMailbox(MailboxRename { mailbox, name }),
            );
        }
    }

    /// Deletes the mailbox with id `mailbox`.
    pub(super) fn delete_mailbox(&mut self, mailbox: String) {
        self.request("Deleting mailbox", Request::DeleteMailbox(mailbox));
    }

    /// A mailbox changed: say so and list the mailboxes again.
    pub(super) fn mailboxes_changed(&mut self, said: String) {
        self.info(said);
        self.request("Loading mailboxes", Request::Mailboxes);
    }

    /// Finds out which accounts there are, to ask which to switch to. Those in the settings are
    /// known here; the open connection may be older than the last change to them.
    pub(super) fn list_accounts(&mut self) {
        if let Accounts::Own(own) = &self.accounts {
            let names = own.names().map(|(name, _)| name.to_owned()).collect();
            self.pick_account(names);
        } else {
            self.request("Listing accounts", Request::Accounts);
        }
    }

    /// Asks which account to switch to.
    pub(super) fn pick_account(&mut self, accounts: Vec<String>) {
        let items = accounts
            .into_iter()
            .map(|name| (name.clone(), name))
            .collect();
        self.overlay = Some(Overlay::Picker(
            Picker::new("Switch account", items),
            PickFor::Account,
        ));
    }

    /// Opens the default account if none could be opened at the start and the config can now say
    /// which it is. Answers whether it did.
    pub(super) fn open_default_account(&mut self) -> bool {
        if self.account.is_some() {
            return false;
        }
        let spec = AccountSpec {
            accounts: self.accounts.clone(),
            account: None,
            database: None,
        };
        let found = spec.named().account;
        if let Some(name) = &found {
            self.switch_account(name);
        }
        found.is_some()
    }

    /// Opens account `name` on a fresh worker, starting again from its mailboxes.
    pub(super) fn switch_account(&mut self, name: &str) {
        if name == self.sidebar.account {
            return;
        }
        self.finish_writes();
        let spec = AccountSpec {
            accounts: self.accounts.clone(),
            account: Some(name.to_owned()),
            database: self.database.clone(),
        };
        *self = Self {
            sidebar: Sidebar::new(name.to_owned(), self.sidebar.views().to_vec()),
            stacked: self.stacked,
            measure: self.measure,
            sidebar_place: self.sidebar_place,
            ..Self::new(&spec, self.settings.clone(), None)
        };
        self.info(format!("Switched to {name}"));
    }
}
