//! The draft being written, kept as it changes so a crash or a closed terminal loses none of it.

use anyhow::{Context, Result};
use rusqlite::params;
use serde::{Deserialize, Serialize};

use super::Store;
use crate::mail::Draft;

/// A draft as it stood when last changed.
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct KeptDraft {
    /// The draft.
    pub draft: Draft,

    /// Editor text that failed to parse into it.
    pub unparsed: Option<String>,
}

impl Store {
    /// Keeps this run's draft, replacing how it was kept before.
    pub fn keep_draft(&self, draft: &KeptDraft) -> Result<()> {
        let json = serde_json::to_string(draft).context("encode the draft")?;
        let row = params![self.account, self.session.name(), json];
        self.db
            .execute("REPLACE INTO draft VALUES (?, ?, ?)", row)
            .context("keep the draft")?;
        Ok(())
    }

    /// Forgets this run's draft, once it is sent, saved or thrown away.
    pub fn drop_draft(&self) -> Result<()> {
        let row = params![self.account, self.session.name()];
        self.db
            .execute("DELETE FROM draft WHERE account = ? AND session = ?", row)
            .context("forget the draft")?;
        Ok(())
    }

    /// Takes over a draft that a run left open when it ended.
    pub fn left_draft(&self) -> Result<Option<KeptDraft>> {
        let select = "SELECT session, json FROM draft WHERE account = ?";
        let mut statement = self.db.prepare(select).context("read kept drafts")?;
        let rows = statement
            .query_map([&self.account], |row| Ok((row.get(0)?, row.get(1)?)))
            .context("read kept drafts")?;
        let rows: Vec<(String, String)> = rows
            .collect::<rusqlite::Result<_>>()
            .context("read kept drafts")?;
        let Some((session, json)) = rows
            .into_iter()
            .find(|(session, _)| self.session.has_ended(session))
        else {
            return Ok(None);
        };
        let adopt = "UPDATE OR REPLACE draft SET session = ? WHERE account = ? AND session = ?";
        let taken = self
            .db
            .execute(adopt, params![self.session.name(), self.account, session])
            .context("take over a kept draft")?;
        if taken == 0 {
            return Ok(None);
        }
        serde_json::from_str(&json)
            .context("decode a kept draft")
            .map(Some)
    }
}

#[cfg(test)]
mod tests {
    use tempfile::TempDir;

    use super::*;
    use crate::mail::{ComposeKind, Template};

    /// A draft with `subject`.
    fn draft(subject: &str) -> KeptDraft {
        let mut draft = Draft::from_template(ComposeKind::New, Template::default());
        subject.clone_into(&mut draft.subject);
        KeptDraft {
            draft,
            unparsed: None,
        }
    }

    #[test]
    fn a_draft_is_taken_over_only_once_its_run_has_ended() {
        let dir = TempDir::new().expect("a temporary directory");
        let path = dir.path().join("nitidus.db");
        let first = Store::open(&path, "demo").expect("a store");
        first.keep_draft(&draft("Old")).expect("kept");
        first.keep_draft(&draft("Plan")).expect("kept");
        let second = Store::open(&path, "demo").expect("a store");

        let while_open = second.left_draft().expect("a look");
        drop(first);
        let after = second.left_draft().expect("a look");

        assert!(while_open.is_none());
        assert_eq!(after.expect("a draft").draft.subject, "Plan");
    }

    #[test]
    fn a_draft_sent_or_thrown_away_does_not_come_back() {
        let dir = TempDir::new().expect("a temporary directory");
        let path = dir.path().join("nitidus.db");
        let first = Store::open(&path, "demo").expect("a store");
        first.keep_draft(&draft("Plan")).expect("kept");
        first.drop_draft().expect("dropped");
        drop(first);

        let second = Store::open(&path, "demo").expect("a store");

        assert!(second.left_draft().expect("a look").is_none());
    }
}
