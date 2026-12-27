//! What nitidus keeps between runs, in one `SQLite` file: mailbox listings and messages read, so
//! opening is instant and works offline; writes not yet confirmed and the draft being written, so
//! a crash loses none; which messages are hidden until later; and who the account knows, from
//! its mail and its address book. Calendars are kept too, for every account.
//!
//! Everything about mail here is a copy except the [`journal`], the draft and the snoozes. The file
//! holds mail, so only its owner can read it.

mod calendar;
mod contacts;
mod drafts;
mod journal;
mod listings;
mod messages;
mod people;
mod session;
mod snoozes;

use std::fs;
use std::path::Path;
use std::time::Duration;

use anyhow::{Context, Result, bail};
use rusqlite::Connection;

pub use self::drafts::KeptDraft;
pub use self::journal::{Entry, Errand};
pub use self::people::Met;
use self::session::OwnSession;

/// How long to wait for another nitidus writing at the same moment.
const BUSY_TIMEOUT: Duration = Duration::from_secs(2);

/// What each version of the file added to the one before; the last is what this build reads and
/// writes. Rows belong to one account each. Journal numbers are never used again (`AUTOINCREMENT`):
/// a run knows its errands by them long after they are crossed out.
const VERSIONS: [&str; 5] = [
    "
    CREATE TABLE mailboxes (
        account TEXT PRIMARY KEY,
        json TEXT NOT NULL
    ) WITHOUT ROWID;
    CREATE TABLE listing (
        account TEXT NOT NULL,
        mailbox TEXT NOT NULL,
        ids TEXT NOT NULL,
        complete INTEGER NOT NULL,
        PRIMARY KEY (account, mailbox)
    ) WITHOUT ROWID;
    CREATE TABLE envelope (
        account TEXT NOT NULL,
        mailbox TEXT NOT NULL,
        id TEXT NOT NULL,
        json TEXT NOT NULL,
        PRIMARY KEY (account, mailbox, id)
    ) WITHOUT ROWID;
    CREATE TABLE message (
        account TEXT NOT NULL,
        message_id TEXT NOT NULL,
        json TEXT NOT NULL,
        used INTEGER NOT NULL,
        PRIMARY KEY (account, message_id)
    );
    CREATE TABLE journal (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        account TEXT NOT NULL,
        session TEXT NOT NULL,
        errand TEXT NOT NULL,
        due INTEGER NOT NULL,
        sent INTEGER NOT NULL DEFAULT 0
    );
    CREATE TABLE snooze (
        account TEXT NOT NULL,
        message_id TEXT NOT NULL,
        until INTEGER NOT NULL,
        PRIMARY KEY (account, message_id)
    ) WITHOUT ROWID;
",
    "
    CREATE TABLE person (
        account TEXT NOT NULL,
        email TEXT NOT NULL,
        name TEXT NOT NULL,
        written INTEGER NOT NULL,
        seen INTEGER NOT NULL,
        PRIMARY KEY (account, email)
    ) WITHOUT ROWID;
    CREATE TABLE draft (
        account TEXT NOT NULL,
        session TEXT NOT NULL,
        json TEXT NOT NULL,
        PRIMARY KEY (account, session)
    ) WITHOUT ROWID;
",
    // The index names messages by number, so they need one that lasts. What only HTML says is
    // indexed when such a message is next kept.
    "
    CREATE TABLE numbered (
        number INTEGER PRIMARY KEY,
        account TEXT NOT NULL,
        message_id TEXT NOT NULL,
        json TEXT NOT NULL,
        used INTEGER NOT NULL,
        UNIQUE (account, message_id)
    );
    INSERT INTO numbered (account, message_id, json, used)
        SELECT account, message_id, json, used FROM message;
    DROP TABLE message;
    ALTER TABLE numbered RENAME TO message;
    CREATE INDEX message_used ON message (used);
    CREATE VIRTUAL TABLE words USING fts5(
        body,
        content = '',
        contentless_delete = 1,
        tokenize = 'unicode61 remove_diacritics 2'
    );
    INSERT INTO words (rowid, body)
        SELECT number, coalesce(json_extract(json, '$.text'), '') FROM message;
",
    "
    CREATE TABLE contacts (
        account TEXT PRIMARY KEY,
        json TEXT NOT NULL
    ) WITHOUT ROWID;
    CREATE TABLE contact_address (
        account TEXT NOT NULL,
        email TEXT NOT NULL,
        name TEXT NOT NULL,
        also TEXT NOT NULL,
        PRIMARY KEY (account, email)
    ) WITHOUT ROWID;
",
    // Calendars belong to no mail account; `source` says whose they are and where.
    "
    CREATE TABLE calendar (
        source TEXT PRIMARY KEY,
        json TEXT NOT NULL
    ) WITHOUT ROWID;
",
];

/// One account's part of the file.
pub struct Store {
    /// The open file.
    db: Connection,

    /// The account every row read and written belongs to.
    account: String,

    /// This run, which owns the journal entries it adds.
    session: OwnSession,
}

impl Store {
    /// Opens the file at `path` for `account`, creating it for its owner's eyes only.
    pub fn open(path: &Path, account: &str) -> Result<Self> {
        let dir = path.parent().context("the database needs a directory")?;
        fs::create_dir_all(dir).with_context(|| format!("create {}", dir.display()))?;
        create_private(path)?;
        let db = Connection::open(path).with_context(|| format!("open {}", path.display()))?;
        let session = OwnSession::start(dir)?;
        Self::over(db, account, session)
    }

    /// A store kept in memory alone, for when there is nowhere to write.
    pub fn in_memory(account: &str) -> Result<Self> {
        let db = Connection::open_in_memory().context("open a database in memory")?;
        Self::over(db, account, OwnSession::unshared())
    }

    /// A store over an open database, its tables made when it is new.
    fn over(db: Connection, account: &str, session: OwnSession) -> Result<Self> {
        db.busy_timeout(BUSY_TIMEOUT)
            .context("set the busy timeout")?;
        db.execute_batch("PRAGMA journal_mode = WAL; PRAGMA synchronous = NORMAL;")
            .context("set up the database")?;
        migrate(&db)?;
        Ok(Self {
            db,
            account: account.to_owned(),
            session,
        })
    }
}

/// Brings the file up to this build's version, and refuses one a later nitidus wrote.
fn migrate(db: &Connection) -> Result<()> {
    let version: u32 = db
        .query_row("PRAGMA user_version", [], |row| row.get(0))
        .context("read the database version")?;
    let Some(missing) = VERSIONS.get(version as usize..) else {
        bail!("the database is version {version}, from a later nitidus");
    };
    for (next, tables) in (version + 1..).zip(missing) {
        let add = format!("BEGIN; {tables} PRAGMA user_version = {next}; COMMIT;");
        db.execute_batch(&add).context("create the tables")?;
    }
    Ok(())
}

/// Creates an empty file only its owner can read, unless there is one.
fn create_private(path: &Path) -> Result<()> {
    let mut options = fs::OpenOptions::new();
    options.append(true).create(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        options.mode(0o600);
    }
    let file = options.open(path);
    drop(file.with_context(|| format!("create {}", path.display()))?);
    Ok(())
}

#[cfg(test)]
mod tests {
    use tempfile::TempDir;

    use super::*;

    #[cfg(unix)]
    #[test]
    fn only_the_owner_can_read_the_file() {
        use std::os::unix::fs::PermissionsExt as _;
        let dir = TempDir::new().expect("a temporary directory");
        let path = dir.path().join("data").join("mail.db");

        let _store = Store::open(&path, "demo").expect("a store");

        let mode = fs::metadata(&path).expect("the file").permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
    }

    #[test]
    fn a_file_from_a_later_version_is_refused_rather_than_misread() {
        let dir = TempDir::new().expect("a temporary directory");
        let path = dir.path().join("mail.db");
        let db = Connection::open(&path).expect("a database");
        db.execute_batch("PRAGMA user_version = 99")
            .expect("a version");

        let error = Store::open(&path, "demo").err().expect("a refusal");

        assert!(error.to_string().contains("version 99"), "{error}");
    }

    #[test]
    fn a_file_from_an_earlier_version_gains_what_it_lacks() {
        let dir = TempDir::new().expect("a temporary directory");
        let path = dir.path().join("nitidus.db");
        let db = Connection::open(&path).expect("a database");
        db.execute_batch(&format!("{} PRAGMA user_version = 1", VERSIONS[0]))
            .expect("the first version");
        let json = r#"{"id":"1","headers":{},"text":"A walrus."}"#;
        db.execute(
            "INSERT INTO message VALUES ('demo', 'a@x.test', ?, 1)",
            [json],
        )
        .expect("a message");
        drop(db);

        let store = Store::open(&path, "demo").expect("a store");

        assert_eq!(store.people("a").expect("the new table"), []);
        let found = store.saying("walrus").expect("the new index");
        assert_eq!(found.into_iter().collect::<Vec<_>>(), ["a@x.test"]);
    }
}
