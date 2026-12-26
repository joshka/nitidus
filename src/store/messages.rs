//! Messages read before, kept to open again at once and offline.
//!
//! They are kept by `Message-ID`, never by the backend's id, which can come to mean another
//! message; one without a `Message-ID` is read afresh each time. What they say is indexed, so a
//! search finds words in them without the backend.

use std::collections::HashSet;

use anyhow::{Context, Result};
use rusqlite::{OptionalExtension as _, params};

use super::Store;
use crate::mail::Message;

/// How many messages are kept, the least recently opened going first.
const KEPT: i64 = 5000;

/// Keeps a message under the number it has, or a new one, answering that.
const KEEP: &str = "INSERT INTO message (account, message_id, json, used)
    VALUES (?, ?, ?, (SELECT coalesce(max(used), 0) + 1 FROM message))
    ON CONFLICT (account, message_id) DO UPDATE SET json = excluded.json, used = excluded.used
    RETURNING number";

/// Drops the messages past the most kept, first from the index, which looks them up.
const DROP_OLD: [&str; 2] = [
    "DELETE FROM words WHERE rowid IN
        (SELECT number FROM message WHERE used <= (SELECT max(used) FROM message) - ?)",
    "DELETE FROM message WHERE used <= (SELECT max(used) FROM message) - ?",
];

/// The width HTML is laid out in to be indexed: wide, so few phrases are broken over lines.
const INDEXED_WIDTH: usize = 1000;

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

    /// The `Message-ID`s of every message kept.
    pub fn kept_messages(&self) -> Result<HashSet<String>> {
        let select = "SELECT message_id FROM message WHERE account = ?";
        let mut statement = self.db.prepare_cached(select).context("list messages")?;
        let rows = statement.query_map([&self.account], |row| row.get(0));
        rows.context("list messages")?
            .collect::<rusqlite::Result<_>>()
            .context("list messages")
    }

    /// Keeps `message`, and drops the least recently opened beyond [`KEPT`].
    pub fn keep_message(&self, message: &Message) -> Result<()> {
        let Some(message_id) = &message.headers.message_id else {
            return Ok(());
        };
        let json = serde_json::to_string(message).context("encode a message")?;
        let write = self.db.unchecked_transaction().context("keep a message")?;
        let number: i64 = write
            .query_row(KEEP, params![self.account, message_id, json], |row| {
                row.get(0)
            })
            .context("keep a message")?;
        write
            .execute("DELETE FROM words WHERE rowid = ?", [number])
            .context("index a message")?;
        write
            .execute(
                "INSERT INTO words (rowid, body) VALUES (?, ?)",
                params![number, message.body(INDEXED_WIDTH)],
            )
            .context("index a message")?;
        for drop_old in DROP_OLD {
            write
                .execute(drop_old, [KEPT])
                .context("drop old messages")?;
        }
        write.commit().context("keep a message")
    }

    /// The `Message-ID`s of the kept messages whose text has the words of `text` in a row, the last
    /// perhaps only begun.
    pub fn saying(&self, text: &str) -> Result<HashSet<String>> {
        if !text.contains(char::is_alphanumeric) {
            return Ok(HashSet::new());
        }
        let select = "SELECT message_id FROM words JOIN message ON number = words.rowid
            WHERE words MATCH ? AND account = ?";
        let phrase = format!("\"{}\"*", text.replace('"', "\"\""));
        let mut statement = self.db.prepare_cached(select).context("search messages")?;
        let rows = statement.query_map(params![phrase, self.account], |row| row.get(0));
        rows.context("search messages")?
            .collect::<rusqlite::Result<_>>()
            .context("search messages")
    }
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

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

    #[rstest]
    #[case::a_word("walrus", true)]
    #[case::begun("wal", true)]
    #[case::not_its_middle("alrus", false)]
    #[case::accents_and_case("CAFE", true)]
    #[case::a_phrase("walrus sang", true)]
    #[case::out_of_order("sang walrus", false)]
    #[case::quotes("the \"walrus", true)]
    #[case::nothing_to_look_for("\"*", false)]
    fn a_message_is_found_by_what_it_says(#[case] text: &str, #[case] found: bool) {
        let store = Store::in_memory("demo").expect("a store");
        let mut kept = message("7", "Notes", "The walrus sang in the café");
        kept.headers.message_id = Some("a@x.test".into());
        store.keep_message(&kept).expect("kept");

        assert_eq!(
            store.saying(text).expect("a search").len(),
            usize::from(found)
        );
    }

    #[test]
    fn a_message_kept_again_is_found_by_what_it_says_now() {
        let store = Store::in_memory("demo").expect("a store");
        for text in ["The walrus", "The otter"] {
            let mut kept = message("7", "Notes", text);
            kept.headers.message_id = Some("a@x.test".into());
            store.keep_message(&kept).expect("kept");
        }

        let found = |word| store.saying(word).expect("a search").len();

        assert_eq!((found("walrus"), found("otter")), (0, 1));
    }
}
