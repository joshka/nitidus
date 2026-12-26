//! Where the accounts come from: nitidus's own settings, or Himalaya's config files.
//!
//! An account is written the same way in either, and Himalaya's own types read it, so every key it
//! has works here. Its commands know only how to read files. For accounts from the settings,
//! [`Accounts::supply`] therefore puts the client a command needs into the session first; nothing
//! is written to disk, as an account may hold a password.

use std::collections::{BTreeMap, HashMap};
use std::fmt;
use std::path::PathBuf;

use anyhow::{Result, anyhow};
use himalaya::account::context::Account;
use himalaya::cli::resolve_account;
use himalaya::config::{AccountConfig, Config};
use himalaya::imap::client::build_imap_client;
use himalaya::jmap::client::build_jmap_client;
use himalaya::session::Session;
use himalaya::unified::client::EmailClient;
use pimalaya_config::toml::TomlConfig as _;
use serde::Deserialize;
use toml::Table;

use super::Address;
use crate::settings::himalaya_configs;

/// Where the accounts come from.
#[derive(Clone, Debug, PartialEq)]
pub enum Accounts {
    /// Himalaya's config files, read as one; the one [`usual_file`] picks when none are named.
    Files(Vec<PathBuf>),

    /// The settings.
    Own(OwnAccounts),
}

impl Accounts {
    /// These accounts now that the settings hold `own`. Files that were named stay; otherwise the
    /// settings come first, and Himalaya's usual files are read only when they hold no account.
    pub fn with_own(self, own: &OwnAccounts) -> Self {
        match self {
            Self::Files(named) if !named.is_empty() => Self::Files(named),
            Self::Files(_) | Self::Own(_) if own.0.is_empty() => Self::Files(Vec::new()),
            Self::Files(_) | Self::Own(_) => Self::Own(own.clone()),
        }
    }

    /// Whether the account `name` is written the same in `other`.
    pub fn agree_on(&self, name: &str, other: &Self) -> bool {
        match (self, other) {
            (Self::Own(own), Self::Own(other)) => own.0.get(name) == other.0.get(name),
            (own, other) => own == other,
        }
    }

    /// The files Himalaya's commands may read. Accounts from the settings name one that can't
    /// exist, as a command that found no client would otherwise go by the usual files, and open an
    /// account of the same name there.
    pub fn files(&self) -> Vec<PathBuf> {
        match self {
            Self::Files(named) if named.is_empty() => vec![usual_file()],
            Self::Files(named) => named.clone(),
            Self::Own(_) => vec![PathBuf::new()],
        }
    }

    /// The account `name`, or the default one, with its name and what all accounts share.
    pub fn resolve(&self, name: Option<&str>) -> Result<(Config, String, AccountConfig)> {
        match self {
            Self::Files(_) => resolve_account(&self.files(), name),
            Self::Own(own) => {
                let mut config = own.config()?;
                let (name, account) = config.take_account(name)?;
                Ok((config, name, account))
            }
        }
    }

    /// The address the account `name` sends from, with the name it goes by.
    pub fn address(&self, name: &str) -> Option<Address> {
        let (shared, _, own) = self.resolve(Some(name)).ok()?;
        let account = Account::from(shared).merge(Account::from(own));
        Some(Address {
            name: account.display_name,
            email: account.email?,
        })
    }

    /// Gives `session` the client that `command` runs over, when it has none and couldn't make one
    /// from files. Himalaya drops a client whose command failed, so this goes before every command.
    pub fn supply(&self, session: &mut Session<'_>, command: &str) -> Result<()> {
        if matches!(self, Self::Files(_)) {
            return Ok(());
        }
        let account = session.account;
        let resolve = || self.resolve(account.name);
        match command {
            "imap" if session.imap.is_none() => {
                let (config, name, own) = resolve()?;
                session.imap = Some(build_imap_client(config, name, own)?);
            }
            "jmap" if session.jmap.is_none() => {
                let (config, name, own) = resolve()?;
                session.jmap = Some(build_jmap_client(config, name, own)?);
            }
            "imap" | "jmap" => {}
            _ if session.email.is_none() => {
                let (config, name, own) = resolve()?;
                session.email = Some(EmailClient::new(config, &name, own, account.backend)?);
            }
            _ => {}
        }
        Ok(())
    }
}

impl From<Vec<PathBuf>> for Accounts {
    fn from(files: Vec<PathBuf>) -> Self {
        Self::Files(files)
    }
}

/// The one of Himalaya's usual files to read. Himalaya itself reads all it finds as one, so a
/// config left behind by an older version would spoil the current one.
fn usual_file() -> PathBuf {
    let ours = himalaya_configs();
    first_there(ours.into_iter().chain(Config::default_paths()))
}

/// The first of `places` that exists, or the very first when none does, for an error to name.
fn first_there(places: impl Iterator<Item = PathBuf>) -> PathBuf {
    let places: Vec<PathBuf> = places.collect();
    let there = places.iter().find(|path| path.exists());
    there.or(places.first()).cloned().unwrap_or_default()
}

/// The `[accounts.<name>]` tables of the settings, kept as written.
#[derive(Clone, Default, Deserialize, PartialEq)]
#[serde(transparent)]
pub struct OwnAccounts(BTreeMap<String, Table>);

impl OwnAccounts {
    /// Each account's name, and whether it is the one opened when none is named.
    pub fn names(&self) -> impl Iterator<Item = (&str, bool)> {
        self.0.iter().map(|(name, table)| {
            let default = table.get("default").and_then(toml::Value::as_bool);
            (name.as_str(), default.unwrap_or_default())
        })
    }

    /// An error naming the first account Himalaya can't read.
    pub fn check(&self) -> Result<()> {
        self.config().map(drop)
    }

    /// The accounts as Himalaya has them after reading a file.
    fn config(&self) -> Result<Config> {
        let accounts = self.0.iter().map(|(name, table)| {
            let account: Result<AccountConfig, _> = table.clone().try_into();
            let account = account.map_err(|e| anyhow!("the account {name}: {}", e.message()))?;
            Ok((name.clone(), account))
        });
        let accounts: Result<HashMap<_, _>> = accounts.collect();
        Ok(Config {
            accounts: accounts?,
            ..Config::default()
        })
    }
}

/// The names alone, as the tables may hold passwords.
impl fmt::Debug for OwnAccounts {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_set().entries(self.0.keys()).finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::demo::{self, Store};
    use crate::mail::jmap_server::{JmapServer, Keeps};
    use crate::mail::{EnvelopePage, MailClient, MessageRef, PageQuery};

    /// The accounts of the settings `text`.
    fn own(text: &str) -> OwnAccounts {
        let mut settings: BTreeMap<String, OwnAccounts> = toml::from_str(text).expect("settings");
        settings.remove("accounts").unwrap_or_default()
    }

    /// The demo's accounts, as if the settings held them.
    fn demo_accounts() -> (tempfile::TempDir, Accounts) {
        let dir = tempfile::tempdir().expect("a temporary directory");
        let config = demo::create(dir.path(), Store::Maildir).expect("the demo account");
        let text = std::fs::read_to_string(&config).expect("the config");
        std::fs::remove_file(config).expect("removed");
        (dir, Accounts::Own(own(&text)))
    }

    #[test]
    fn an_account_in_the_settings_needs_no_himalaya_file_even_after_a_failure() {
        let (_dir, accounts) = demo_accounts();
        let mut client = MailClient::new(accounts, None);
        let inbox = PageQuery::first("INBOX".into(), None);
        let before = client.list_envelopes(&inbox).expect("a page");
        let gone = MessageRef {
            mailbox: "INBOX".into(),
            id: "gone".into(),
        };
        client.read_message(&gone).expect_err("no such message");

        let after = client.list_envelopes(&inbox).expect("a page");

        let ids = |page: EnvelopePage| -> Vec<String> {
            page.envelopes.into_iter().map(|mail| mail.id).collect()
        };
        assert_ne!(before.envelopes.len(), 0);
        assert_eq!(ids(after), ids(before));
    }

    #[test]
    fn a_jmap_account_in_the_settings_serves_the_commands_of_its_own() {
        let server = JmapServer::start(Keeps::Open, |method, _| match method {
            "Email/get" => serde_json::json!({
                "accountId": "A", "state": "1", "notFound": [],
                "list": [{"id": "1", "messageId": ["a@x.test"], "mailboxIds": {"R": true}}],
            }),
            _ => serde_json::json!({}),
        });
        let mut client = MailClient::new(Accounts::Own(own(&server.config())), None);

        let found = client.find_messages("R", &["a@x.test".into()], &["1".into()]);

        assert_eq!(found.expect("a search"), ["1"]);
    }

    #[test]
    fn the_settings_name_their_accounts_and_the_default() {
        let (_dir, accounts) = demo_accounts();
        let mut client = MailClient::new(accounts, None);

        let names = client.accounts().expect("the accounts");

        assert_eq!(names, ["demo", "work"]);
        assert_eq!(client.default_account().as_deref(), Some("demo"));
    }

    #[test]
    fn named_files_come_before_the_settings_and_the_usual_files_after() {
        let own = own("[accounts.a]\n");
        let named = Accounts::Files(vec!["/a.toml".into()]);
        let usual = Accounts::Files(Vec::new());

        assert_eq!(named.clone().with_own(&own), named);
        assert_eq!(usual.clone().with_own(&own), Accounts::Own(own.clone()));
        assert_eq!(Accounts::Own(own).with_own(&OwnAccounts::default()), usual);
    }

    #[test]
    fn one_usual_file_is_read_and_the_first_place_is_named_when_there_is_none() {
        let dir = tempfile::tempdir().expect("a temporary directory");
        let places = ["none", "current", "old"].map(|name| dir.path().join(name));
        let pick = || first_there(places.iter().cloned());

        let before = pick();
        std::fs::write(&places[2], "").expect("written");
        let only_old = pick();
        std::fs::write(&places[1], "").expect("written");

        assert_eq!(
            [before, only_old, pick()],
            [0, 2, 1].map(|i| places[i].clone())
        );
    }

    #[test]
    fn a_password_is_in_neither_an_error_nor_the_debug_output() {
        let own =
            own("[accounts.a]\nimap.server = \"x\"\nimap.sasl.plain.password = \"hunter2\"\n");

        let error = own.check().expect_err("a refusal");

        let said = format!("{error:#} {own:?}");
        assert!(
            said.starts_with("the account a: ") && !said.contains("hunter2"),
            "{said}"
        );
    }
}
