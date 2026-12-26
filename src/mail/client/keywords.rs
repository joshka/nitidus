//! Keywords of any name. `flag add` takes only the few every backend has, so others go through the
//! commands of the backend itself. So do labels, which JMAP alone has.

use anyhow::{Result, bail};
use himalaya::unified::backend::Backend;
use himalaya::unified::capability::Resolution;

use super::{JmapEmails, MailClient};
use crate::mail::{FlagChange, Labeling, Placed, Receipt, Selection};

impl MailClient {
    /// Sets or clears the keyword a server calls `name`.
    pub(super) fn set_keyword(
        &mut self,
        selection: &Selection,
        name: &str,
        change: FlagChange,
    ) -> Result<Receipt> {
        match self.storage()? {
            Some(Backend::Jmap) => self.set_jmap_keyword(&selection.ids, name, change)?,
            Some(Backend::Imap) => self.set_imap_keyword(selection, name, change)?,
            _ => bail!("only JMAP and IMAP accounts keep {name}"),
        }
        Ok(Receipt::default())
    }

    /// Whether the account's mail is files, which a listing walks while a write renames them.
    pub fn keeps_files(&self) -> bool {
        let storage = self.storage().ok().flatten();
        matches!(storage, Some(Backend::Maildir | Backend::Mbox))
    }

    /// The backend the ids of this account belong to.
    fn storage(&self) -> Result<Option<Backend>> {
        let account = &self.session.account;
        let (_, name, config) = self.accounts.resolve(account.name)?;
        Ok(Resolution::of(&name, &config, account.backend).storage)
    }

    /// Every mailbox each of these messages is in, where a message can be in several.
    pub fn read_labels(&mut self, ids: &[String]) -> Result<Vec<Placed>> {
        self.require_labels()?;
        let argv = ["jmap", "email", "get", "--"].into_iter();
        let found: JmapEmails = self
            .run(argv.chain(ids.iter().map(String::as_str)))?
            .decode()?;
        let placed = found.emails.into_iter().map(|email| Placed {
            id: email.id,
            mailboxes: email.mailbox_ids.into_keys().collect(),
        });
        Ok(placed.collect())
    }

    /// Puts a label on messages or takes it off. Doing it again changes nothing, and a JMAP id
    /// stays with its message, so it needs no looking up.
    pub fn label(&mut self, labeling: &Labeling) -> Result<Receipt> {
        self.require_labels()?;
        let option = match labeling.change {
            FlagChange::Add => "--add-mailbox",
            FlagChange::Remove => "--remove-mailbox",
        };
        let Selection { mailbox, ids } = &labeling.selection;
        let argv = ["jmap", "email", "update", option, mailbox, "--"].into_iter();
        self.run(argv.chain(ids.iter().map(String::as_str)))?;
        Ok(Receipt::default())
    }

    /// Refuses an account whose messages are each in one mailbox.
    fn require_labels(&self) -> Result<()> {
        match self.storage()? {
            Some(Backend::Jmap) => Ok(()),
            _ => bail!("labels need a JMAP account; move or copy the message instead"),
        }
    }

    /// Sets or clears a keyword over JMAP.
    fn set_jmap_keyword(&mut self, ids: &[String], name: &str, change: FlagChange) -> Result<()> {
        let option = match change {
            FlagChange::Add => "--add-keyword",
            FlagChange::Remove => "--remove-keyword",
        };
        let argv = ["jmap", "email", "update", option, name, "--"].into_iter();
        self.run(argv.chain(ids.iter().map(String::as_str)))?;
        Ok(())
    }

    /// Sets or clears a keyword over IMAP.
    fn set_imap_keyword(
        &mut self,
        selection: &Selection,
        name: &str,
        change: FlagChange,
    ) -> Result<()> {
        let (mailbox, uids) = (selection.mailbox.as_str(), selection.ids.join(","));
        let argv = ["imap", "store", "-m", mailbox, "--action", change.verb()];
        self.run(argv.into_iter().chain(["-f", name, "--", &uids]))?;
        Ok(())
    }
}
