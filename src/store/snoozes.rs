//! Messages put off until later, by `Message-ID`. Only nitidus hides them; the mailbox itself is
//! untouched, so another client still shows them.

use std::collections::HashMap;

use anyhow::{Context, Result};
use jiff::Timestamp;
use rusqlite::params;

use super::Store;

impl Store {
    /// Hides the messages with these `Message-ID`s until `until`.
    pub fn snooze(&self, message_ids: &[String], until: Timestamp) -> Result<()> {
        for id in message_ids {
            self.db
                .prepare_cached("REPLACE INTO snooze VALUES (?, ?, ?)")
                .and_then(|mut keep| keep.execute(params![self.account, id, until.as_second()]))
                .context("snooze a message")?;
        }
        Ok(())
    }

    /// Brings messages back now.
    pub fn wake(&self, message_ids: &[String]) -> Result<()> {
        for id in message_ids {
            self.db
                .prepare_cached("DELETE FROM snooze WHERE account = ? AND message_id = ?")
                .and_then(|mut drop_one| drop_one.execute(params![self.account, id]))
                .context("wake a message")?;
        }
        Ok(())
    }

    /// Every snoozed message and when it comes back, those already due included.
    pub fn snoozes(&self) -> Result<HashMap<String, Timestamp>> {
        let select = "SELECT message_id, until FROM snooze WHERE account = ?";
        let mut statement = self.db.prepare(select).context("read snoozes")?;
        let rows = statement
            .query_map([&self.account], |row| {
                let until: i64 = row.get(1)?;
                let until = Timestamp::from_second(until);
                Ok((row.get(0)?, until.unwrap_or_default()))
            })
            .context("read snoozes")?;
        rows.collect::<rusqlite::Result<_>>()
            .context("read snoozes")
    }
}

#[cfg(test)]
mod tests {
    use jiff::SignedDuration;

    use super::*;

    #[test]
    fn a_snoozed_message_is_listed_until_woken() {
        let store = Store::in_memory("demo").expect("a store");
        let later = Timestamp::now() + SignedDuration::from_hours(3);
        store
            .snooze(&["a".into(), "b".into()], later)
            .expect("snoozed");
        store.wake(&["a".into()]).expect("woken");

        let snoozes = store.snoozes().expect("snoozes");

        let until: Vec<(&str, i64)> = snoozes
            .iter()
            .map(|(id, until)| (id.as_str(), until.as_second()))
            .collect();
        assert_eq!(until, [("b", later.as_second())]);
    }
}
