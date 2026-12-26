//! What nitidus keeps between runs, in one `SQLite` file: mailbox listings and messages read, so
//! opening is instant and works offline; writes not yet confirmed, so a crash loses none; snoozed
//! messages; and the people written to and from.
//!
//! Everything about mail here is a copy except the [`journal`] and the snoozes. The file holds
//! mail, so only its owner can read it.

mod journal;
mod listings;
mod messages;
mod session;

use std::fs;
use std::path::Path;
use std::time::Duration;

use anyhow::{Context, Result, bail};
use rusqlite::Connection;

pub use self::journal::{Entry, Errand};
use self::session::OwnSession;

/// The layout of the file this build reads and writes.
const VERSION: i64 = 1;

/// How long to wait for another nitidus writing at the same moment.
const BUSY_TIMEOUT: Duration = Duration::from_secs(2);

/// The tables, one row per account and thing.
const SCHEMA: &str = "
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
";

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

/// Makes the tables of a new file, and refuses one a later nitidus wrote.
fn migrate(db: &Connection) -> Result<()> {
    let version: i64 = db
        .query_row("PRAGMA user_version", [], |row| row.get(0))
        .context("read the database version")?;
    match version {
        VERSION => Ok(()),
        0 => {
            let create = format!("BEGIN; {SCHEMA} PRAGMA user_version = {VERSION}; COMMIT;");
            db.execute_batch(&create).context("create the tables")
        }
        newer => bail!("the database is version {newer}, from a later nitidus"),
    }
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
}
