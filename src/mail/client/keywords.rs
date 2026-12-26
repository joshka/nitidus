//! Keywords of any name. `flag add` takes only the few every backend has, so others go through the
//! commands of the backend itself. So do labels, which JMAP alone has.

use anyhow::{Result, bail};
use himalaya::unified::backend::Backend;
use himalaya::unified::capability::Resolution;
use itertools::Itertools as _;

use super::{JmapEmails, MailClient};
use crate::mail::{FlagChange, Labeling, Placed, Reach, Receipt, Role, Selection};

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
    pub(super) fn storage(&self) -> Result<Option<Backend>> {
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

    /// Which of the messages `ids` are in `mailbox` before they are moved there, as the label they
    /// have.
    pub fn labeled_already(&mut self, ids: &[String], mailbox: &str) -> Result<Option<Labeling>> {
        if self.require_labels().is_err() {
            return Ok(None);
        }
        let placed = match self.read_labels(ids) {
            Err(error) if Reach::of(&error) == Reach::Refused => return Ok(None),
            placed => placed?.into_iter(),
        };
        let ids: Vec<String> = placed
            .filter(|message| message.is_in(mailbox))
            .map(|message| message.id)
            .collect();
        Ok((!ids.is_empty()).then(|| Labeling {
            selection: Selection {
                mailbox: mailbox.to_owned(),
                ids,
            },
            change: FlagChange::Add,
        }))
    }

    /// Takes messages just put in the trash out of every other mailbox, answering the labels they
    /// had.
    /// They are deleted by now, so a server that refuses this is let be.
    pub fn leave_all_but_trash(&mut self, ids: &[String]) -> Result<Vec<Labeling>> {
        if self.require_labels().is_err() {
            return Ok(Vec::new());
        }
        let labelings = self.labels_beside_trash(ids)?;
        for labeling in &labelings {
            if let Err(error) = self.label(labeling)
                && Reach::of(&error) != Reach::Refused
            {
                return Err(error);
            }
        }
        Ok(labelings.iter().map(Labeling::reversed).collect())
    }

    /// What takes those of the messages `ids` that are in the trash out of their other mailboxes.
    fn labels_beside_trash(&mut self, ids: &[String]) -> Result<Vec<Labeling>> {
        let mut placed = self.read_labels(ids)?;
        placed.retain(|message| message.mailboxes.len() > 1);
        if placed.is_empty() {
            return Ok(Vec::new());
        }
        let mailboxes = self.list_mailboxes()?;
        let trash = mailboxes
            .iter()
            .find(|mailbox| mailbox.role() == Role::Trash);
        let Some(trash) = trash.map(|trash| trash.id.as_str()) else {
            return Ok(Vec::new());
        };
        placed.retain(|message| message.is_in(trash));
        let each = placed.into_iter().flat_map(|Placed { id, mailboxes }| {
            let others = mailboxes.into_iter().filter(|mailbox| mailbox != trash);
            others.map(move |mailbox| (mailbox, id.clone()))
        });
        let by_mailbox = each.into_group_map().into_iter();
        let labelings = by_mailbox.map(|(mailbox, ids)| Labeling {
            selection: Selection { mailbox, ids },
            change: FlagChange::Remove,
        });
        Ok(labelings.collect())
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
