//! Writes the user made that the backend hasn't confirmed, written down before the screen changes.
//!
//! A run that ends early leaves its entries behind, and the next one finishes them. Messages are
//! kept by `Message-ID` as well as by id, because the backend may have renumbered them since: an
//! old id must never pick out another message.

use anyhow::{Context, Result};
use jiff::Timestamp;
use rusqlite::params;
use serde::{Deserialize, Serialize};

use super::Store;
use crate::mail::{Draft, FlagUpdate, Labeling, Selection, Transfer};

/// A write to finish.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum Errand {
    /// Messages to move.
    Move {
        /// The messages and where they go.
        transfer: Transfer,

        /// Their `Message-ID`s.
        message_ids: Vec<String>,
    },

    /// Messages to delete.
    Delete {
        /// The messages.
        selection: Selection,

        /// Their `Message-ID`s.
        message_ids: Vec<String>,
    },

    /// A keyword to set or clear.
    Flag {
        /// The change and the messages it is made to.
        update: FlagUpdate,

        /// Their `Message-ID`s.
        message_ids: Vec<String>,
    },

    /// Messages to copy.
    Copy {
        /// The messages and where the copies go.
        transfer: Transfer,

        /// Their `Message-ID`s.
        message_ids: Vec<String>,
    },

    /// A label to put on messages or take off.
    Label(Labeling),

    /// A draft to send.
    Send(Box<Draft>),

    /// A draft to save to the drafts mailbox.
    Save(Box<Draft>),
}

impl Errand {
    /// The messages it takes out of their mailbox, to be given new ids, and their `Message-ID`s.
    pub fn moving_mut(&mut self) -> Option<(&mut Selection, &[String])> {
        match self {
            Self::Move {
                transfer,
                message_ids,
            } => Some((&mut transfer.from, message_ids)),
            Self::Delete {
                selection,
                message_ids,
            } => Some((selection, message_ids)),
            Self::Send(_)
            | Self::Save(_)
            | Self::Copy { .. }
            | Self::Label(_)
            | Self::Flag { .. } => None,
        }
    }

    /// The messages it takes out of their mailbox, if it does.
    pub fn leaving(&self) -> Option<&Selection> {
        match self {
            Self::Move { transfer, .. } => Some(&transfer.from),
            Self::Delete { selection, .. } => Some(selection),
            Self::Flag { .. }
            | Self::Copy { .. }
            | Self::Label(_)
            | Self::Send(_)
            | Self::Save(_) => None,
        }
    }
}

/// An errand in the journal.
#[derive(Clone, Debug)]
pub struct Entry {
    /// Its number.
    pub id: i64,

    /// What is to be done.
    pub errand: Errand,

    /// When it is to go out.
    pub due: Timestamp,

    /// Whether it was handed to the backend, which may or may not have done it.
    pub sent: bool,
}

/// A journal row, before its owner is checked.
type Row = (i64, String, String, i64, bool);

impl Store {
    /// Writes down `errand`, due at `due`, answering its number.
    pub fn journal(&self, errand: &Errand, due: Timestamp) -> Result<i64> {
        let json = serde_json::to_string(errand).context("encode a journal entry")?;
        let insert = "INSERT INTO journal (account, session, errand, due) VALUES (?, ?, ?, ?)";
        let row = params![self.account, self.session.name(), json, due.as_second()];
        self.db
            .execute(insert, row)
            .context("write to the journal")?;
        Ok(self.db.last_insert_rowid())
    }

    /// Notes that the entry was handed to the backend.
    pub fn journal_sent(&self, id: i64) -> Result<()> {
        self.db
            .execute("UPDATE journal SET sent = 1 WHERE id = ?", [id])
            .context("update the journal")?;
        Ok(())
    }

    /// Notes that the backend was never reached, so the entry can go out as if for the first time.
    pub fn journal_held(&self, id: i64) -> Result<()> {
        self.db
            .execute("UPDATE journal SET sent = 0 WHERE id = ?", [id])
            .context("update the journal")?;
        Ok(())
    }

    /// Crosses out an entry that is done, or was taken back.
    pub fn journal_done(&self, id: i64) -> Result<()> {
        self.db
            .execute("DELETE FROM journal WHERE id = ?", [id])
            .context("update the journal")?;
        Ok(())
    }

    /// Every account with entries due by `now`, whether or not a run is looking after them.
    pub fn owing(&self, now: Timestamp) -> Result<Vec<String>> {
        let select = "SELECT DISTINCT account FROM journal WHERE due <= ? ORDER BY account";
        let mut statement = self.db.prepare(select).context("read the journal")?;
        let accounts = statement
            .query_map([now.as_second()], |row| row.get(0))
            .context("read the journal")?;
        accounts
            .collect::<rusqlite::Result<_>>()
            .context("read the journal")
    }

    /// Takes over the entries of runs that ended before finishing them, oldest first.
    pub fn take_over(&self) -> Result<Vec<Entry>> {
        self.take_over_until(i64::MAX)
    }

    /// As [`Self::take_over`], but leaves what is due after `now`.
    pub fn take_over_due(&self, now: Timestamp) -> Result<Vec<Entry>> {
        self.take_over_until(now.as_second())
    }

    /// Takes over what ended runs left that is due by the Unix time `then`.
    fn take_over_until(&self, then: i64) -> Result<Vec<Entry>> {
        let mut entries = Vec::new();
        for (id, session, errand, due, sent) in self.journal_rows()? {
            if due > then || !self.session.has_ended(&session) {
                continue;
            }
            let adopt = "UPDATE journal SET session = ? WHERE id = ? AND session = ?";
            let taken = self
                .db
                .execute(adopt, params![self.session.name(), id, session])
                .context("take over a journal entry")?;
            if taken == 1 {
                entries.push(Entry {
                    id,
                    errand: serde_json::from_str(&errand).context("decode a journal entry")?,
                    due: Timestamp::from_second(due).unwrap_or_default(),
                    sent,
                });
            }
        }
        Ok(entries)
    }

    /// Every entry of the account.
    fn journal_rows(&self) -> Result<Vec<Row>> {
        let select =
            "SELECT id, session, errand, due, sent FROM journal WHERE account = ? ORDER BY id";
        let mut statement = self.db.prepare(select).context("read the journal")?;
        let rows = statement
            .query_map([&self.account], |row| {
                Ok((
                    row.get(0)?,
                    row.get(1)?,
                    row.get(2)?,
                    row.get(3)?,
                    row.get(4)?,
                ))
            })
            .context("read the journal")?;
        rows.collect::<rusqlite::Result<_>>()
            .context("read the journal")
    }
}

#[cfg(test)]
mod tests {
    use tempfile::TempDir;

    use super::*;

    /// A delete of one message.
    fn errand() -> Errand {
        Errand::Delete {
            selection: Selection {
                mailbox: "INBOX".into(),
                ids: vec!["7".into()],
            },
            message_ids: vec!["a@x.test".into()],
        }
    }

    #[test]
    fn a_run_that_ended_leaves_its_entries_to_the_next_one_only() {
        let dir = TempDir::new().expect("a temporary directory");
        let path = dir.path().join("mail.db");
        let first = Store::open(&path, "demo").expect("a store");
        let kept = first
            .journal(&errand(), Timestamp::now())
            .expect("an entry");
        first.journal_sent(kept).expect("a note");
        let other = Store::open(&path, "demo").expect("a second store");
        let while_running = other.take_over().expect("the journal").len();
        drop(first);

        let taken = other.take_over().expect("the journal");
        let again = other.take_over().expect("the journal").len();

        assert_eq!((while_running, taken.len(), again), (0, 1, 0));
        assert_eq!((taken[0].id, taken[0].sent), (kept, true));
    }

    #[test]
    fn a_number_is_never_given_twice() {
        let store = Store::in_memory("demo").expect("a store");
        let first = store
            .journal(&errand(), Timestamp::now())
            .expect("an entry");
        store.journal_done(first).expect("crossed out");

        let second = store
            .journal(&errand(), Timestamp::now())
            .expect("an entry");

        assert_ne!(first, second);
    }

    #[test]
    fn an_entry_crossed_out_is_not_left_behind() {
        let dir = TempDir::new().expect("a temporary directory");
        let path = dir.path().join("mail.db");
        let first = Store::open(&path, "demo").expect("a store");
        let done = first
            .journal(&errand(), Timestamp::now())
            .expect("an entry");
        first.journal_done(done).expect("crossed out");
        drop(first);

        let next = Store::open(&path, "demo").expect("a store");

        assert!(next.take_over().expect("the journal").is_empty());
    }
}
