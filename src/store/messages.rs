//! Messages read before, kept to open again at once and offline.
//!
//! They are kept by `Message-ID`, never by the backend's id, which can come to mean another
//! message; one without a `Message-ID` is read afresh each time.

use anyhow::{Context, Result};
use rusqlite::{OptionalExtension as _, params};

use super::Store;
use crate::mail::Message;

/// How many messages are kept, the least recently opened going first.
const KEPT: i64 = 2000;

impl Store {
    /// The message whose `Message-ID` is `message_id`, when it was kept.
    pub fn message(&self, message_id: &str) -> Result<Option<Message>> {
        let select = "SELECT json FROM message WHERE account = ? AND message_id = ?";
        let json: Option<String> = self
            .db
            .query_row(select, params![self.account, message_id], |row| row.get(0))
            .optional()
            .context("read a kept message")?;
        json.map(|json| serde_json::from_str(&json).context("decode a kept message"))
            .transpose()
    }

    /// Whether the message whose `Message-ID` is `message_id` was kept.
    pub fn has_message(&self, message_id: &str) -> Result<bool> {
        let select = "SELECT 1 FROM message WHERE account = ? AND message_id = ?";
        let found = self
            .db
            .query_row(select, params![self.account, message_id], |_| Ok(()))
            .optional()
            .context("look for a kept message")?;
        Ok(found.is_some())
    }

    /// Keeps `message`, and drops the least recently opened beyond [`KEPT`].
    pub fn keep_message(&self, message: &Message) -> Result<()> {
        let Some(message_id) = &message.headers.message_id else {
            return Ok(());
        };
        let json = serde_json::to_string(message).context("encode a message")?;
        let next = "(SELECT coalesce(max(used), 0) + 1 FROM message)";
        let insert = format!("REPLACE INTO message VALUES (?, ?, ?, {next})");
        self.db
            .execute(&insert, params![self.account, message_id, json])
            .context("keep a message")?;
        let oldest = "DELETE FROM message WHERE used <= (SELECT max(used) FROM message) - ?";
        self.db
            .execute(oldest, [KEPT])
            .context("drop old messages")?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mail::fixtures::message;

    #[test]
    fn a_message_is_found_again_by_its_message_id() {
        let store = Store::in_memory("demo").expect("a store");
        let mut kept = message("7", "Notes", "The body");
        kept.headers.message_id = Some("a@x.test".into());
        store.keep_message(&kept).expect("kept");
        store
            .keep_message(&message("8", "No id", "Lost"))
            .expect("no error");

        let back = store.message("a@x.test").expect("no error");
        let other = store.message("b@x.test").expect("no error");

        assert_eq!(
            back.and_then(|message| message.text),
            Some("The body".into())
        );
        assert!(other.is_none());
    }
}
