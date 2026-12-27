//! The session every command of the run goes through, and how a command's output is captured.

mod contacts;
mod holding;
mod images;
mod jmap;
mod keywords;
mod masked;
mod push;
mod writing;

use std::collections::HashMap;
use std::fmt;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, anyhow};
use clap::Parser;
use himalaya::cli::Command;
use himalaya::error::{ErrorCode, code};
use himalaya::session::{Session, SessionAccount};
use himalaya::unified::backend::Backend;
use pimalaya_cli::error::partial_outcome_of;
use pimalaya_cli::output::Bytes;
use pimalaya_cli::printer::Printer;
use pimalaya_config::toml::ConfigMissingError;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::Value;

pub use self::holding::{HeldMail, Hold};
pub use self::masked::{MaskedAddress, MaskedState};
pub use self::push::Change;
use super::{
    Accounts, DeleteAction, EnvelopePage, FlagChange, Keyword, Mailbox, Message, MessageRef,
    PageQuery, Reach, Receipt, Selection, Transfer,
};

/// How long a kept connection may sit unused before a write opens another. Web servers close theirs
/// after as little as five seconds, and Himalaya notices only once it has written into it.
const IDLE: Duration = Duration::from_secs(4);

/// How soon a read must have failed to be worth trying again. One that took longer has already
/// kept the user waiting for a silent server.
const FAILED_FAST: Duration = Duration::from_secs(5);

/// What to do about a kept connection, which the server may have closed while it sat unused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kept {
    /// Open another first when it sat too long. A write that fails halfway may have been done, so
    /// it must not find out by trying.
    Renew,

    /// Use it, and go again over another when it is gone.
    Retry,
}

/// One Himalaya session, kept for the whole run so a network client connects once.
pub struct MailClient {
    /// Where the account is written.
    accounts: Accounts,

    /// The session; it borrows the config paths and account name for the process's lifetime.
    session: Session<'static>,

    /// What to do about its connection when it was made earlier.
    kept: Kept,

    /// When it last ran a command.
    used: Instant,

    /// Whether the server took a message to hold and didn't, so it isn't trusted with another.
    ignores_delays: bool,
}

impl MailClient {
    /// A session over `account` (the default one when `None`) of `accounts`. Nothing connects until
    /// the first command.
    pub fn new(accounts: impl Into<Accounts>, account: Option<String>) -> Self {
        let accounts = accounts.into();
        let config_paths: &'static [PathBuf] = Vec::leak(accounts.files());
        let name = account.map(|name| &*String::leak(name));
        let account = SessionAccount {
            config_paths,
            name,
            backend: Backend::Auto,
        };
        Self {
            accounts,
            session: Session {
                account,
                ..Session::default()
            },
            kept: Kept::Renew,
            used: Instant::now(),
            ignores_delays: false,
        }
    }

    /// This client for commands that change nothing, so one that fails may run again.
    pub fn for_reading(self) -> Self {
        Self {
            kept: Kept::Retry,
            ..self
        }
    }

    /// Lets go of every connection, so the next command opens another.
    pub fn hang_up(&mut self) {
        self.session.email = None;
        (self.session.imap, self.session.jmap) = (None, None);
    }

    /// Keeps the connection alive after an idle period (`NOOP` on IMAP).
    pub fn keep_alive(&mut self) -> Result<()> {
        self.session.keep_alive()
    }

    /// The configured account names.
    pub fn accounts(&mut self) -> Result<Vec<String>> {
        let listed = self.listed_accounts()?.into_iter();
        Ok(listed.map(|account| account.name).collect())
    }

    /// The name of the account used when none is named; `None` when the config can't say, which the
    /// first real command then explains.
    pub fn default_account(&mut self) -> Option<String> {
        let mut accounts = self.listed_accounts().ok()?.into_iter();
        accounts
            .find(|account| account.default)
            .map(|account| account.name)
    }

    /// The configured accounts. Himalaya's command lists only those in files.
    fn listed_accounts(&mut self) -> Result<Vec<AccountName>> {
        if let Accounts::Own(own) = &self.accounts {
            let names = own.names().map(|(name, default)| AccountName {
                name: name.to_owned(),
                default,
            });
            return Ok(names.collect());
        }
        let listing: AccountListing = self.run(["account", "list"])?.decode()?;
        Ok(listing.accounts)
    }

    /// The account's mailboxes.
    pub fn list_mailboxes(&mut self) -> Result<Vec<Mailbox>> {
        let listing: MailboxListing = self.run(["mailbox", "list"])?.decode()?;
        Ok(listing.mailboxes)
    }

    /// The account's mailboxes with how many unread messages each has, where the backend can say
    /// cheaply.
    pub fn count_mailboxes(&mut self) -> Result<Vec<Mailbox>> {
        let listing: MailboxListing = self.run(["mailbox", "list", "--counts"])?.decode()?;
        Ok(listing.mailboxes)
    }

    /// The ids `mailbox` now gives the messages with these `Message-ID`s, leaving out any it
    /// doesn't hold.
    ///
    /// `once` are the ids they had, perhaps in another mailbox. They count only over JMAP, where an
    /// id stays with its message.
    pub fn find_messages(
        &mut self,
        mailbox: &str,
        message_ids: &[String],
        once: &[String],
    ) -> Result<Vec<String>> {
        match self.search_messages(mailbox, message_ids) {
            Err(error) if code(&error) == Some(ErrorCode::SearchUnsupported) => {
                self.look_up_messages(mailbox, message_ids, once)
            }
            found => found,
        }
    }

    /// The ids of the messages with these `Message-ID`s, by searching `mailbox` for each.
    fn search_messages(&mut self, mailbox: &str, message_ids: &[String]) -> Result<Vec<String>> {
        let mut ids = Vec::new();
        for message_id in message_ids {
            let search = format!("mid:\"{}\"", message_id.replace('"', ""));
            let page = self.list_envelopes(&PageQuery::first(mailbox.to_owned(), Some(search)))?;
            let same = page
                .envelopes
                .into_iter()
                .filter(|envelope| envelope.message_id.as_ref() == Some(message_id));
            ids.extend(same.map(|envelope| envelope.id));
        }
        Ok(ids)
    }

    /// Those of the JMAP ids `once` that are in `mailbox` and have one of these `Message-ID`s.
    fn look_up_messages(
        &mut self,
        mailbox: &str,
        message_ids: &[String],
        once: &[String],
    ) -> Result<Vec<String>> {
        if once.is_empty() {
            return Ok(Vec::new());
        }
        let argv = ["jmap", "email", "get", "--"].into_iter();
        let found: JmapEmails = self
            .run(argv.chain(once.iter().map(String::as_str)))?
            .decode()?;
        let same = found.emails.into_iter().filter(|email| {
            let named = email
                .message_id
                .iter()
                .flatten()
                .any(|id| message_ids.contains(id));
            named && email.mailbox_ids.contains_key(mailbox)
        });
        Ok(same.map(|email| email.id).collect())
    }

    /// One page of a mailbox listing or search.
    pub fn list_envelopes(&mut self, query: &PageQuery) -> Result<EnvelopePage> {
        let (page, size) = (query.page.to_string(), query.size.to_string());
        let mailbox = query.mailbox.as_str();
        let mut argv = vec!["envelope"];
        let verb = if query.search.is_some() {
            "search"
        } else {
            "list"
        };
        argv.extend([
            verb,
            "-m",
            mailbox,
            "-p",
            &page,
            "-s",
            &size,
            "--has-attachment",
        ]);
        if let Some(search) = &query.search {
            argv.extend(["--", search]);
        }
        self.run(argv)?.decode()
    }

    /// Reads a message, its flags left alone.
    pub fn read_message(&mut self, message: &MessageRef) -> Result<Message> {
        let argv = ["message", "read", "-m", &message.mailbox, "--", &message.id];
        let mut read: Message = self.run(argv)?.decode()?;
        if let Some(part) = read.calendar_part().map(str::to_owned) {
            read.calendar = self.read_calendar(message, &part)?;
        }
        Ok(read)
    }

    /// The calendar text in `part` of a message, which `message read` only names. `None` when the
    /// backend won't give it, so the rest of the message can still be read.
    fn read_calendar(&mut self, message: &MessageRef, part: &str) -> Result<Option<String>> {
        let dir = tempfile::tempdir().context("create a temporary directory")?;
        let paths = match self.download_attachments(message, Some(part), dir.path()) {
            Err(error) if Reach::of(&error) == Reach::Refused => return Ok(None),
            paths => paths?,
        };
        let Some(path) = paths.first() else {
            return Ok(None);
        };
        let bytes = std::fs::read(path).context("read the calendar part")?;
        Ok(Some(String::from_utf8_lossy(&bytes).into_owned()))
    }

    /// The raw RFC 5322 source, flags left alone.
    pub fn read_source(&mut self, message: &MessageRef) -> Result<Vec<u8>> {
        let argv = [
            "message",
            "read",
            "-m",
            &message.mailbox,
            "--raw",
            "--",
            &message.id,
        ];
        let printed = self.run(argv)?;
        printed.bytes.context("himalaya printed no message bytes")
    }

    /// Sets or clears `keyword` on the selected messages.
    pub fn set_flag(
        &mut self,
        selection: &Selection,
        keyword: Keyword,
        change: FlagChange,
    ) -> Result<Receipt> {
        if let Some(name) = keyword.raw_name() {
            return self.set_keyword(selection, name, change);
        }
        let argv = [
            "flag",
            change.verb(),
            "-m",
            &selection.mailbox,
            "-f",
            keyword.name(),
            "--",
        ];
        self.run_on(&argv, &selection.ids)
    }

    /// Moves messages to another mailbox, changing the keywords the transfer names first, while
    /// their ids are known. A backend that can't keep a keyword still moves them.
    pub fn move_messages(&mut self, transfer: &Transfer) -> Result<Receipt> {
        for &(keyword, change) in &transfer.marks {
            let marked = self.set_flag(&transfer.from, keyword, change);
            if let Err(error) = marked
                && Reach::of(&error) != Reach::Refused
            {
                return Err(error);
            }
        }
        let already = self.labeled_already(&transfer.from.ids, &transfer.to)?;
        let argv = [
            "message",
            "move",
            "-f",
            &transfer.from.mailbox,
            "-t",
            &transfer.to,
            "--",
        ];
        let mut receipt = self.run_on(&argv, &transfer.from.ids)?;
        receipt.labels.extend(already);
        Ok(receipt)
    }

    /// Copies messages to another mailbox.
    pub fn copy_messages(&mut self, transfer: &Transfer) -> Result<Receipt> {
        let argv = [
            "message",
            "copy",
            "-f",
            &transfer.from.mailbox,
            "-t",
            &transfer.to,
            "--",
        ];
        self.run_on(&argv, &transfer.from.ids)
    }

    /// Moves messages to the trash, or deletes them for good when already there. One with labels
    /// loses those too, or it would still be listed under them.
    pub fn delete_messages(&mut self, selection: &Selection) -> Result<Receipt> {
        let argv = ["message", "delete", "-m", &selection.mailbox, "--"];
        let mut receipt = self.run_on(&argv, &selection.ids)?;
        if receipt.action == Some(DeleteAction::MovedToTrash) {
            receipt.labels = self.leave_all_but_trash(&selection.ids)?;
        }
        Ok(receipt)
    }

    /// Creates a mailbox.
    pub fn create_mailbox(&mut self, name: &str) -> Result<()> {
        self.run(["mailbox", "create", "--", name])?;
        Ok(())
    }

    /// Renames the mailbox with id `mailbox` to `name`.
    pub fn rename_mailbox(&mut self, mailbox: &str, name: &str) -> Result<()> {
        self.run(["mailbox", "rename", "--", mailbox, name])?;
        Ok(())
    }

    /// Deletes a mailbox and everything in it.
    pub fn delete_mailbox(&mut self, mailbox: &str) -> Result<()> {
        self.run(["mailbox", "delete", "--", mailbox])?;
        Ok(())
    }

    /// Writes the message's attachments, or `only` one by id, to `dir`, returning the paths
    /// written.
    pub fn download_attachments(
        &mut self,
        message: &MessageRef,
        only: Option<&str>,
        dir: &Path,
    ) -> Result<Vec<String>> {
        let dir = dir
            .to_str()
            .context("the download directory is not UTF-8")?;
        let argv = [
            "attachment",
            "download",
            "-m",
            &message.mailbox,
            "-d",
            dir,
            "--",
            &message.id,
        ];
        let printed = self.run(argv.into_iter().chain(only))?;
        let mut paths = Vec::new();
        collect_paths(printed.value.as_ref(), &mut paths);
        Ok(paths)
    }

    /// Runs `argv` followed by `ids` and decodes its receipt.
    fn run_on(&mut self, argv: &[&str], ids: &[String]) -> Result<Receipt> {
        let argv = argv.iter().copied().chain(ids.iter().map(String::as_str));
        self.run(argv)?.decode()
    }

    /// Runs one command over the session. A partial outcome is a result, its receipt naming the
    /// items that failed.
    fn run<'a>(&mut self, argv: impl IntoIterator<Item = &'a str>) -> Result<Captured> {
        self.run_into(Format::Json, argv)
    }

    /// Runs one command, which prints into a printer for `format`. A connection kept from an
    /// earlier command may be gone; see [`Kept`].
    fn run_into<'a>(
        &mut self,
        format: Format,
        argv: impl IntoIterator<Item = &'a str>,
    ) -> Result<Captured> {
        let argv: Vec<&str> = argv.into_iter().collect();
        if self.kept == Kept::Renew && self.used.elapsed() > IDLE {
            self.hang_up();
        }
        let kept = self.session.is_connected()
            || self.session.imap.is_some()
            || self.session.jmap.is_some();
        let started = Instant::now();
        let result = self.run_once(format, &argv);
        let gone = |error| Reach::of(error) != Reach::Refused && started.elapsed() < FAILED_FAST;
        if kept && self.kept == Kept::Retry && result.as_ref().is_err_and(gone) {
            return self.run_once(format, &argv);
        }
        result
    }

    /// Runs one command, once.
    fn run_once(&mut self, format: Format, argv: &[&str]) -> Result<Captured> {
        let mut printer = Captured {
            format,
            ..Captured::default()
        };
        let line = Line::try_parse_from(argv).map_err(|error| anyhow!("{error}"))?;
        let command = argv.first().copied().unwrap_or_default();
        let supplied = self.accounts.supply(&mut self.session, command);
        let result = supplied.and_then(|()| line.command.execute(&mut printer, &mut self.session));
        self.used = Instant::now();
        match result {
            Ok(()) => Ok(printer),
            Err(error) if partial_outcome_of(&error).is_some() => Ok(printer),
            Err(error) => Err(naming_files(error, &self.accounts)),
        }
    }
}

/// `error`, naming the config files when it is about several. Himalaya reads those named together
/// as one, and an error in the whole names none of them. Without any file, it only says where its
/// own would go.
fn naming_files(error: anyhow::Error, accounts: &Accounts) -> anyhow::Error {
    let Accounts::Files(given) = accounts else {
        return error;
    };
    if given.is_empty() && error.is::<ConfigMissingError>() {
        return error.context("no accounts in nitidus's settings or Himalaya's");
    }
    if error.to_string() != "Parse TOML config error" {
        return error;
    }
    let names: Vec<String> = given
        .iter()
        .map(|path| path.display().to_string())
        .collect();
    error.context(format!("read together: {}", names.join(" and ")))
}

/// A Himalaya command line without the binary name or global flags; the session fixes those.
#[derive(Debug, Parser)]
#[command(no_binary_name = true)]
struct Line {
    /// The command.
    #[command(subcommand)]
    command: Command,
}

/// What a command printed: its JSON value, or the bytes of a raw read.
#[derive(Debug, Default)]
struct Captured {
    /// The value printed under `--json`.
    value: Option<Value>,

    /// The bytes `message read --raw` printed.
    bytes: Option<Vec<u8>>,

    /// What the command is told to print.
    format: Format,
}

/// What a command is told to print.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Format {
    /// JSON, as under `--json`.
    #[default]
    Json,

    /// What it prints without `--json`: for a built message, the message itself.
    Raw,
}

impl Captured {
    /// The printed value decoded as `T`.
    fn decode<T: DeserializeOwned>(self) -> Result<T> {
        let value = self.value.context("himalaya printed no result")?;
        serde_json::from_value(value).context("decode himalaya's answer")
    }
}

impl Printer for Captured {
    fn out<T: fmt::Display + Serialize>(&mut self, data: T) -> Result<()> {
        self.value = Some(serde_json::to_value(&data)?);
        Ok(())
    }

    fn event<T: fmt::Display + Serialize>(&mut self, _event: T) -> Result<()> {
        Ok(())
    }

    fn out_bytes(&mut self, bytes: Bytes) -> Result<()> {
        self.bytes = Some(bytes.data);
        Ok(())
    }

    fn is_json(&self) -> bool {
        self.format == Format::Json
    }
}

/// The `account list` answer.
#[derive(Deserialize)]
struct AccountListing {
    /// The configured accounts.
    accounts: Vec<AccountName>,
}

/// One account of the listing.
#[derive(Deserialize)]
struct AccountName {
    /// The account's name in the config.
    name: String,

    /// Whether it is the one used when none is named.
    #[serde(default)]
    default: bool,
}

/// The `mailbox list` answer.
#[derive(Deserialize)]
struct MailboxListing {
    /// The account's mailboxes.
    mailboxes: Vec<Mailbox>,
}

/// The `jmap email get` answer.
#[derive(Deserialize)]
struct JmapEmails {
    /// The messages found.
    emails: Vec<JmapEmail>,
}

/// Where one JMAP message is.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct JmapEmail {
    /// Its id.
    id: String,

    /// Its `Message-ID`s, without angle brackets.
    message_id: Option<Vec<String>>,

    /// The mailboxes holding it, by id.
    mailbox_ids: HashMap<String, bool>,
}

/// Every `path` string anywhere in `value`: the files `attachment download` wrote.
fn collect_paths(value: Option<&Value>, paths: &mut Vec<String>) {
    match value {
        Some(Value::Object(map)) => {
            if let Some(Value::String(path)) = map.get("path") {
                paths.push(path.clone());
            }
            map.values()
                .for_each(|value| collect_paths(Some(value), paths));
        }
        Some(Value::Array(list)) => list
            .iter()
            .for_each(|value| collect_paths(Some(value), paths)),
        Some(Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_)) | None => {}
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::mail::jmap_server::{JmapServer, Keeps};

    #[test]
    fn a_write_opens_a_connection_when_the_kept_one_sat_unused() {
        let server = JmapServer::start(Keeps::Answers(2), |method, _| match method {
            "Mailbox/set" => json!({ "accountId": "A", "created": { "new": { "id": "W" } } }),
            _ => json!({ "accountId": "A", "state": "1", "list": [], "notFound": [] }),
        });
        let mut client = server.client();
        client.list_mailboxes().expect("the mailboxes");
        client.used -= IDLE * 2;

        let made = client.create_mailbox("Work").map_err(|e| format!("{e:#}"));

        assert_eq!((made, server.called("Mailbox/set")), (Ok(()), 1));
    }

    #[test]
    fn a_mistake_in_config_files_read_together_names_them() {
        let dir = tempfile::TempDir::new().expect("a temporary directory");
        let (new, old) = (dir.path().join("new.toml"), dir.path().join("old.toml"));
        std::fs::write(&new, "[accounts.a]\nemail = \"a@x.test\"\n").expect("written");
        std::fs::write(&old, "[accounts.a]\nbackend = \"imap\"\n").expect("written");
        let mut client = MailClient::new(vec![new.clone(), old.clone()], None);

        let error = client.list_mailboxes().expect_err("a mistake").to_string();

        let names = format!("{} and {}", new.display(), old.display());
        assert_eq!(error, format!("read together: {names}"));
    }

    #[test]
    fn written_paths_are_found_wherever_the_answer_nests_them() {
        let answer = json!({ "attachments": [{ "path": "/a.pdf", "id": "1" }, { "path": "/b.txt" }], "other": { "path": "/c" } });
        let mut paths = Vec::new();

        collect_paths(Some(&answer), &mut paths);

        assert_eq!(paths, ["/a.pdf", "/b.txt", "/c"]);
    }

    #[test]
    fn an_argv_himalaya_refuses_is_an_error_not_a_panic() {
        let mut client = MailClient::new(Vec::new(), None);

        let error = client.run(["no-such-command"]).expect_err("a refusal");

        assert!(error.to_string().contains("no-such-command"), "{error}");
    }
}
