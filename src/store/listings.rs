//! Mailbox listings: the ids in the backend's order, and an envelope for each.

use std::collections::HashMap;

use anyhow::{Context, Result};
use rusqlite::{OptionalExtension as _, params};

use super::Store;
use crate::mail::{Envelope, Mailbox};
use crate::model::{Extent, Mirror};

/// Between ids in a listing's row. No backend's id holds a newline.
const SEPARATOR: &str = "\n";

impl Store {
    /// The account's mailboxes as last listed, none when they never were.
    pub fn mailboxes(&self) -> Result<Vec<Mailbox>> {
        let select = "SELECT json FROM mailboxes WHERE account = ?";
        let json: Option<String> = self
            .db
            .query_row(select, [&self.account], |row| row.get(0))
            .optional()
            .context("read the mailboxes")?;
        json.map_or_else(
            || Ok(Vec::new()),
            |json| serde_json::from_str(&json).context("decode the mailboxes"),
        )
    }

    /// Keeps the account's mailboxes.
    pub fn keep_mailboxes(&self, mailboxes: &[Mailbox]) -> Result<()> {
        let json = serde_json::to_string(mailboxes).context("encode the mailboxes")?;
        self.db
            .execute(
                "REPLACE INTO mailboxes VALUES (?, ?)",
                params![self.account, json],
            )
            .context("keep the mailboxes")?;
        Ok(())
    }

    /// The copy of `mailbox` kept from before, `None` when it was never listed.
    pub fn listing(&self, mailbox: &str) -> Result<Option<Mirror>> {
        let select = "SELECT ids, complete FROM listing WHERE account = ? AND mailbox = ?";
        let row: Option<(String, bool)> = self
            .db
            .query_row(select, params![self.account, mailbox], |row| {
                Ok((row.get(0)?, row.get(1)?))
            })
            .optional()
            .context("read a listing")?;
        let Some((ids, complete)) = row else {
            return Ok(None);
        };
        let mut envelopes = self.envelopes(mailbox)?;
        let listed: Vec<Envelope> = ids
            .split(SEPARATOR)
            .filter_map(|id| envelopes.remove(id))
            .collect();
        let extent = if complete {
            Extent::Whole
        } else {
            Extent::Part
        };
        Ok(Some(Mirror::new(listed, extent)))
    }

    /// Keeps `mirror` as the copy of `mailbox`: `changed` are the envelopes that are new or may
    /// have changed, `left` the ids that are gone.
    pub fn keep_listing(
        &mut self,
        mailbox: &str,
        mirror: &Mirror,
        changed: &[Envelope],
        left: &[String],
    ) -> Result<()> {
        let ids: Vec<&str> = mirror
            .envelopes()
            .iter()
            .map(|envelope| envelope.id.as_str())
            .collect();
        let write = self.db.transaction().context("write a listing")?;
        {
            let mut keep = write.prepare_cached("REPLACE INTO envelope VALUES (?, ?, ?, ?)")?;
            for envelope in changed {
                let json = serde_json::to_string(envelope).context("encode an envelope")?;
                keep.execute(params![self.account, mailbox, envelope.id, json])?;
            }
            let mut drop_one = write.prepare_cached(
                "DELETE FROM envelope WHERE account = ? AND mailbox = ? AND id = ?",
            )?;
            for id in left {
                drop_one.execute(params![self.account, mailbox, id])?;
            }
            write.execute(
                "REPLACE INTO listing VALUES (?, ?, ?, ?)",
                params![self.account, mailbox, ids.join(SEPARATOR), mirror.complete],
            )?;
        }
        write.commit().context("write a listing")
    }

    /// Every envelope kept for `mailbox`, by id.
    fn envelopes(&self, mailbox: &str) -> Result<HashMap<String, Envelope>> {
        let select = "SELECT json FROM envelope WHERE account = ? AND mailbox = ?";
        let mut statement = self.db.prepare_cached(select).context("read envelopes")?;
        let rows = statement
            .query_map(params![self.account, mailbox], |row| {
                row.get::<_, String>(0)
            })
            .context("read envelopes")?;
        let mut envelopes = HashMap::new();
        for json in rows {
            let json = json.context("read an envelope")?;
            let envelope: Envelope = serde_json::from_str(&json).context("decode an envelope")?;
            envelopes.insert(envelope.id.clone(), envelope);
        }
        Ok(envelopes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mail::fixtures::envelope;

    #[test]
    fn a_listing_comes_back_in_order_with_what_left_gone() {
        let mut store = Store::in_memory("demo").expect("a store");
        let all = vec![
            envelope("2", "Bo", "Two", 1, &["seen"]),
            envelope("1", "Ada", "One", 2, &[]),
            envelope("3", "Cy", "Three", 3, &[]),
        ];
        let mut mirror = Mirror::new(all.clone(), Extent::Whole);
        store
            .keep_listing("INBOX", &mirror, &all, &[])
            .expect("kept");
        mirror.update(|envelopes| envelopes.retain(|envelope| envelope.id != "1"));
        store
            .keep_listing("INBOX", &mirror, &[], &["1".to_owned()])
            .expect("kept");

        let back = store
            .listing("INBOX")
            .expect("a listing")
            .expect("one kept");

        assert_eq!(
            (back.envelopes(), back.complete),
            (&[all[0].clone(), all[2].clone()][..], true)
        );
        assert!(store.listing("Archive").expect("no error").is_none());
    }
}
