//! The calendars as last listed, to show at once and offline.

use anyhow::{Context, Result};
use rusqlite::{OptionalExtension as _, params};

use super::Store;
use crate::calendar::Agenda;

impl Store {
    /// The calendars kept from `source`, empty when they were never listed.
    pub fn agenda(&self, source: &str) -> Result<Agenda> {
        let select = "SELECT json FROM calendar WHERE source = ?";
        let json: Option<String> = self
            .db
            .query_row(select, [source], |row| row.get(0))
            .optional()
            .context("read the calendars")?;
        json.map_or_else(
            || Ok(Agenda::default()),
            |json| serde_json::from_str(&json).context("decode the calendars"),
        )
    }

    /// Keeps `agenda` in place of what was kept from `source` before.
    pub fn keep_agenda(&mut self, source: &str, agenda: &Agenda) -> Result<()> {
        let json = serde_json::to_string(agenda).context("encode the calendars")?;
        let replace = "REPLACE INTO calendar VALUES (?, ?)";
        let kept = self.db.execute(replace, params![source, json]);
        kept.map(drop).context("keep the calendars")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::calendar::Calendar;

    #[test]
    fn calendars_are_kept_by_where_they_are_from() {
        let mut store = Store::in_memory("demo").expect("a store");
        let agenda = Agenda {
            calendars: vec![Calendar {
                id: "home".to_owned(),
                name: "Home".to_owned(),
                events: true,
                tasks: false,
            }],
            ..Agenda::default()
        };

        store.keep_agenda("rae a.test", &agenda).expect("kept");

        assert_eq!(store.agenda("rae a.test").expect("read"), agenda);
        assert_eq!(store.agenda("rae b.test").expect("read"), Agenda::default());
    }
}
