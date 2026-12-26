//! Finishing what no running nitidus looks after: mail due to go out from an account that isn't
//! open, and writes a run left when it ended early.
//!
//! It works from the journal alone, so the app does it for its other accounts and `nitidus send`
//! does it for all of them without a screen.

use std::path::Path;

use anyhow::Result;
use jiff::Timestamp;

use super::request::finish;
use super::{AccountSpec, Reach};
use crate::mail::{Draft, MailClient, Receipt, Submit};
use crate::store::{Entry, Errand, Store};

/// What was finished, and what couldn't be.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Cleared {
    /// How many messages were sent.
    pub sent: usize,

    /// How many other changes were made.
    pub finished: usize,

    /// What went wrong, one line each.
    pub problems: Vec<String>,
}

/// How an entry ended.
enum Outcome {
    /// Mail went out.
    Sent,

    /// Another change was made.
    Finished,

    /// Something to tell the user.
    Problem(String),
}

/// Finishes what is due in every account but `open`, which the app sees to itself.
pub fn clear(spec: &AccountSpec, open: Option<&str>) -> Result<Cleared> {
    let mut cleared = Cleared::default();
    let Some(database) = spec.database.as_deref().filter(|path| path.exists()) else {
        return Ok(cleared);
    };
    for account in Store::open(database, "")?.owing(Timestamp::now())? {
        if open == Some(account.as_str()) {
            continue;
        }
        for outcome in clear_account(spec, database, &account)? {
            cleared.add(&account, outcome);
        }
    }
    Ok(cleared)
}

impl Cleared {
    /// Counts one outcome of `account`.
    fn add(&mut self, account: &str, outcome: Outcome) {
        match outcome {
            Outcome::Sent => self.sent += 1,
            Outcome::Finished => self.finished += 1,
            Outcome::Problem(problem) => self.problems.push(format!("{account}: {problem}")),
        }
    }
}

/// Finishes what is due in `account`, oldest first.
fn clear_account(spec: &AccountSpec, database: &Path, account: &str) -> Result<Vec<Outcome>> {
    let store = Store::open(database, account)?;
    let entries = store.take_over_due(Timestamp::now())?;
    let mut client = MailClient::new(spec.accounts.clone(), Some(account.to_owned()));
    let outcomes = entries
        .into_iter()
        .map(|entry| clear_entry(&mut client, &store, entry));
    outcomes.collect()
}

/// Finishes one entry, noting first that it is being done: whatever happens next, mail is not sent
/// twice.
fn clear_entry(client: &mut MailClient, store: &Store, entry: Entry) -> Result<Outcome> {
    store.journal_sent(entry.id)?;
    match entry.errand {
        Errand::Send(draft) if entry.sent => save_unsure(client, store, entry.id, draft),
        Errand::Send(draft) => send(client, store, entry.id, draft),
        errand @ (Errand::Move { .. }
        | Errand::Copy { .. }
        | Errand::Label(_)
        | Errand::Delete { .. }
        | Errand::Flag { .. }
        | Errand::Save(_)) => redo(client, store, entry.id, errand),
    }
}

/// Sends mail that was never tried. Refused, it is saved to Drafts; without a connection, it is
/// left for another time.
fn send(client: &mut MailClient, store: &Store, id: i64, draft: Box<Draft>) -> Result<Outcome> {
    let error = match client.submit(&draft, Submit::Send) {
        Ok(receipt) => {
            store.journal_done(id)?;
            return Ok(went(&receipt));
        }
        Err(error) => error,
    };
    let subject = draft.subject.clone();
    match Reach::of(&error) {
        Reach::Unreached => store.journal_held(id)?,
        Reach::Lost => {}
        Reach::Refused => {
            if finish(client, Errand::Send(draft)).is_ok() {
                store.journal_done(id)?;
                let problem = format!("“{subject}” is in Drafts, not sent: {error:#}");
                return Ok(Outcome::Problem(problem));
            }
        }
    }
    Ok(Outcome::Problem(format!("“{subject}” not sent: {error:#}")))
}

/// Mail that was sent, though keeping a copy of it may have failed.
fn went(receipt: &Receipt) -> Outcome {
    match receipt.errors.first() {
        None => Outcome::Sent,
        Some(error) => Outcome::Problem(format!("sent, but {error}")),
    }
}

/// Saves mail that may have been sent, and says so.
fn save_unsure(
    client: &mut MailClient,
    store: &Store,
    id: i64,
    draft: Box<Draft>,
) -> Result<Outcome> {
    let subject = draft.subject.clone();
    let problem = match finish(client, Errand::Send(draft)) {
        Ok(()) => {
            store.journal_done(id)?;
            format!("“{subject}” may not have been sent; it is in Drafts")
        }
        Err(error) => format!("“{subject}” may not have been sent: {error:#}"),
    };
    Ok(Outcome::Problem(problem))
}

/// Does another change again, on those of its messages that are still there. One the backend
/// refuses is dropped, as the app does.
fn redo(client: &mut MailClient, store: &Store, id: i64, errand: Errand) -> Result<Outcome> {
    let done = finish(client, errand);
    let refused = done
        .as_ref()
        .is_err_and(|error| Reach::of(error) == Reach::Refused);
    if done.is_ok() || refused {
        store.journal_done(id)?;
    }
    Ok(match done {
        Ok(()) => Outcome::Finished,
        Err(error) => Outcome::Problem(format!("{error:#}")),
    })
}

#[cfg(test)]
mod tests {
    use jiff::SignedDuration;
    use tempfile::TempDir;

    use super::*;
    use crate::demo::{Demo, Store as DemoStore};
    use crate::mail::{ComposeKind, PageQuery};

    /// A demo with a draft to itself in the journal of `demo`, due at `due`, left by a run that
    /// ended.
    fn left(due: Timestamp) -> (TempDir, Demo, AccountSpec, i64) {
        let dir = TempDir::new().expect("a temporary directory");
        let demo = Demo::create(None, DemoStore::Maildir).expect("the demo");
        let spec = AccountSpec {
            database: Some(dir.path().join("mail.db")),
            ..demo.account(None)
        };
        let template = MailClient::new(spec.accounts.clone(), Some("demo".into()))
            .template(&ComposeKind::New, None)
            .expect("a template");
        let mut draft = Draft::from_template(ComposeKind::New, template);
        draft.to = vec!["rae@nitidus.test".into()];
        "Due".clone_into(&mut draft.subject);
        let id = store(&spec)
            .journal(&Errand::Send(Box::new(draft)), due)
            .expect("an entry");
        (dir, demo, spec, id)
    }

    /// The journal and all, as a run on `demo` sees it.
    fn store(spec: &AccountSpec) -> Store {
        let path = spec.database.as_deref().expect("a database");
        Store::open(path, "demo").expect("a store")
    }

    /// How many messages of `mailbox` have the subject "Due".
    fn count(spec: &AccountSpec, mailbox: &str) -> usize {
        let mut client = MailClient::new(spec.accounts.clone(), Some("demo".into()));
        let query = PageQuery::first(mailbox.into(), None);
        let page = client.list_envelopes(&query).expect("a page");
        let due = page.envelopes.iter();
        due.filter(|envelope| envelope.subject.as_deref() == Some("Due"))
            .count()
    }

    #[test]
    fn mail_that_is_due_is_sent_once() {
        let (_dir, _demo, spec, _) = left(Timestamp::now());

        let first = clear(&spec, None).expect("cleared");
        let second = clear(&spec, None).expect("cleared");

        assert_eq!((first.sent, first.problems), (1, Vec::new()));
        assert_eq!(second, Cleared::default());
        assert_eq!(count(&spec, "Sent"), 1);
    }

    #[test]
    fn mail_due_later_or_in_an_open_account_is_left_alone() {
        let (_dir, _demo, later, _) = left(Timestamp::now() + SignedDuration::from_hours(1));
        let (_other_dir, _other, open, _) = left(Timestamp::now());

        let cleared = [clear(&later, None), clear(&open, Some("demo"))];

        for cleared in cleared {
            assert_eq!(cleared.expect("cleared"), Cleared::default());
        }
        assert_eq!(store(&later).take_over().expect("the journal").len(), 1);
    }

    #[test]
    fn mail_a_running_nitidus_holds_is_left_to_it() {
        let (_dir, _demo, spec, _) = left(Timestamp::now());
        let running = store(&spec);
        let _held = running.take_over().expect("the journal");

        assert_eq!(clear(&spec, None).expect("cleared"), Cleared::default());
    }

    #[test]
    fn mail_that_may_have_been_sent_goes_to_drafts() {
        let (_dir, _demo, spec, id) = left(Timestamp::now());
        store(&spec).journal_sent(id).expect("a note");

        let cleared = clear(&spec, None).expect("cleared");

        assert_eq!((cleared.sent, cleared.problems.len()), (0, 1));
        assert_eq!((count(&spec, "Sent"), count(&spec, "Drafts")), (0, 1));
    }
}
