//! nitidus's own settings, `~/.config/nitidus/config.toml` unless told otherwise.
//!
//! It holds the accounts, and how mail is shown and handled. Without accounts here, Himalaya's file
//! is read for them. Everything else has a default, so the file need not exist, and a key it
//! doesn't know is an error rather than a silent typo.

mod write;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};
use std::{env, fs};

use anyhow::{Context, Result, anyhow, bail};
use serde::Deserialize;

use crate::calendar::CalendarAccount;
use crate::cli::ThemeChoice;
use crate::mail::{OwnAccounts, email_of};
use crate::model::{Query, Rule};
use crate::ui::theme::Theme;

/// How often the settings file is looked at.
const WATCH_EVERY: Duration = Duration::from_secs(1);

/// Everything the file can say.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "kebab-case", deny_unknown_fields, default)]
pub struct Settings {
    /// Where the settings were read from, and where new views and rules are added.
    #[serde(skip)]
    pub path: PathBuf,

    /// The palette the command line picked, which the file doesn't change.
    #[serde(skip)]
    pub picked_theme: Option<ThemeChoice>,

    /// The accounts, written as in Himalaya's config.
    pub accounts: OwnAccounts,

    /// The calendars, shown whichever account is open.
    pub calendar: Option<CalendarAccount>,

    /// The palette, unless the command line picks one.
    pub theme: Option<ThemeChoice>,

    /// How the list opens.
    pub list: ListSettings,

    /// How messages are read.
    pub read: ReadSettings,

    /// How long things can be taken back.
    pub undo: UndoSettings,

    /// How mailboxes are kept up to date.
    pub sync: SyncSettings,

    /// Saved searches for the sidebar, replacing the built-in ones.
    pub views: Option<Vec<ViewSetting>>,

    /// How new mail is announced.
    pub notify: NotifySettings,

    /// More addresses each account sends from, by the account's name.
    pub senders: BTreeMap<String, Vec<String>>,

    /// Whose keys to follow, under any of `keys`.
    pub key_style: KeyStyle,

    /// Keys for commands, by the name the palette gives them with dashes for spaces.
    pub keys: BTreeMap<String, Keys>,

    /// Whether clicks and the wheel are nitidus's. The terminal then selects text with Shift held.
    pub mouse: Mouse,

    /// What to do by itself with new mail in the inbox.
    pub rules: Vec<Rule>,
}

impl Settings {
    /// The palette to draw with.
    pub fn palette(&self) -> Theme {
        self.theme_choice().resolve()
    }

    /// The palette picked, on the command line or else in the file.
    pub fn theme_choice(&self) -> ThemeChoice {
        let choice = self.picked_theme.or(self.theme);
        choice.unwrap_or(ThemeChoice::Auto)
    }
}

/// How the list opens; every one of these has a key to change it for the run.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case", deny_unknown_fields, default)]
pub struct ListSettings {
    /// Where the reader goes.
    pub reader: ReaderPlace,

    /// When the sidebar is there.
    pub sidebar: SidebarPlace,

    /// Whether conversations and notifications fold into one row.
    pub bundles: bool,

    /// Whether notification subjects are tidied.
    pub tidy_subjects: bool,
}

/// Where the reader goes on a wide terminal.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum ReaderPlace {
    /// Below a full-width list.
    Below,

    /// Beside a narrow one.
    Beside,
}

/// When the sidebar is there on a wide terminal.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum SidebarPlace {
    /// Always.
    Shown,

    /// Only while it has the keys.
    WhenUsed,
}

/// How messages are read.
#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(rename_all = "kebab-case", deny_unknown_fields, default)]
pub struct ReadSettings {
    /// Seconds a message is shown before it counts as read, so skimming past leaves it unread.
    seen_after: f64,

    /// How many of the following messages to fetch ahead.
    pub fetch_ahead: usize,

    /// The most columns a message's text is wrapped to.
    pub width: u16,

    /// How the images in HTML mail are drawn.
    pub images: Images,
}

/// How the images in HTML mail are drawn.
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum Images {
    /// As themselves where the terminal can, else as their words.
    #[default]
    Auto,

    /// As themselves where the terminal can, else in colored blocks.
    Blocks,

    /// Never; as their words.
    Off,
}

/// How long things can be taken back.
#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(rename_all = "kebab-case", deny_unknown_fields, default)]
pub struct UndoSettings {
    /// Seconds a move, delete or send waits before it goes to the backend.
    pub seconds: u32,
}

/// How mailboxes are kept up to date.
#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(rename_all = "kebab-case", deny_unknown_fields, default)]
pub struct SyncSettings {
    /// Seconds between checks for new mail.
    check_every: u64,

    /// The most messages listed per mailbox, newest first; searches reach the rest.
    pub limit: usize,

    /// How many of each mailbox's newest messages are fetched to be read offline.
    pub keep: usize,
}

/// How new mail is announced while another window is in front.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "kebab-case", deny_unknown_fields, default)]
pub struct NotifySettings {
    /// Whether it is.
    pub new_mail: bool,

    /// A command run with a title and a text, rather than asking the terminal.
    pub command: Option<String>,
}

/// Whose keys the app follows.
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum KeyStyle {
    /// nitidus's own.
    #[default]
    Nitidus,

    /// Fastmail's web app, where it has a key for the same thing.
    Fastmail,
}

/// One key or several, as `ctrl-x`, `space` or a character.
#[derive(Clone, Debug, Deserialize)]
#[serde(untagged)]
pub enum Keys {
    /// One.
    One(String),

    /// Several.
    Several(Vec<String>),
}

/// Whether the mouse is used.
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum Mouse {
    /// It is.
    #[default]
    On,

    /// It is left to the terminal.
    Off,
}

/// A saved search.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case", deny_unknown_fields)]
pub struct ViewSetting {
    /// The name the sidebar shows.
    pub name: String,

    /// The search.
    pub query: String,
}

impl Default for ListSettings {
    fn default() -> Self {
        Self {
            reader: ReaderPlace::Below,
            sidebar: SidebarPlace::Shown,
            bundles: true,
            tidy_subjects: true,
        }
    }
}

impl Default for ReadSettings {
    fn default() -> Self {
        Self {
            seen_after: 1.0,
            fetch_ahead: 2,
            width: 84,
            images: Images::default(),
        }
    }
}

impl Default for UndoSettings {
    fn default() -> Self {
        Self { seconds: 5 }
    }
}

impl Default for NotifySettings {
    fn default() -> Self {
        Self {
            new_mail: true,
            command: None,
        }
    }
}

impl Keys {
    /// Each key's name.
    pub fn names(&self) -> &[String] {
        match self {
            Self::One(name) => std::slice::from_ref(name),
            Self::Several(names) => names,
        }
    }
}

impl Default for SyncSettings {
    fn default() -> Self {
        Self {
            check_every: 30,
            limit: 10_000,
            keep: 100,
        }
    }
}

impl ReadSettings {
    /// How long a message is shown before it counts as read.
    pub fn seen_after(&self) -> Duration {
        Duration::try_from_secs_f64(self.seen_after).unwrap_or_default()
    }
}

impl SyncSettings {
    /// How long between checks for new mail.
    pub fn check_every(&self) -> Duration {
        Duration::from_secs(self.check_every.max(1))
    }
}

impl Settings {
    /// Reads the settings at `path`; a missing file means the defaults.
    pub fn load(path: &Path) -> Result<Self> {
        let text = match fs::read_to_string(path) {
            Ok(text) => text,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => String::new(),
            Err(error) => {
                return Err(error).with_context(|| format!("read {}", path.display()));
            }
        };
        let settings: Self = toml::from_str(&text)
            .map_err(|error| without_source(&error, &text))
            .with_context(|| format!("in {}", path.display()))?;
        settings
            .check()
            .with_context(|| format!("in {}", path.display()))?;
        Ok(Self {
            path: path.to_owned(),
            ..settings
        })
    }

    /// An error naming the first account or search that can't be read.
    fn check(&self) -> Result<()> {
        self.accounts.check()?;
        let mut senders = self.senders.values().flatten();
        if let Some(lost) = senders.find(|sender| !email_of(sender).contains('@')) {
            bail!("the sender {lost:?} is not an address");
        }
        for view in self.views.iter().flatten() {
            Query::parse(&view.query)
                .map_err(|error| anyhow!("the view {}: {error}", view.name))?;
        }
        Ok(())
    }

    /// The default path: `$XDG_CONFIG_HOME/nitidus/config.toml`, else under `~/.config`.
    pub fn default_path() -> PathBuf {
        home_dir("XDG_CONFIG_HOME", ".config").join("nitidus/config.toml")
    }
}

/// Where Himalaya's config may be, by the rule nitidus's own settings go by: under
/// `$XDG_CONFIG_HOME` when that is set, then under `~/.config`.
pub fn himalaya_configs() -> [PathBuf; 2] {
    let file = "himalaya/config.toml";
    [
        home_dir("XDG_CONFIG_HOME", ".config").join(file),
        home().join(".config").join(file),
    ]
}

/// What `error` says and the line of `text` it is on. By itself it would quote that line, which may
/// hold a password.
fn without_source(error: &toml::de::Error, text: &str) -> anyhow::Error {
    let before = error.span().and_then(|span| text.get(..span.start));
    let line = before.map(|before| before.matches('\n').count() + 1);
    let line = line.map_or_else(String::new, |line| format!("line {line}: "));
    anyhow!("{line}{}", error.message())
}

/// Notices changes to the settings file.
pub struct Watch {
    /// The file.
    path: PathBuf,

    /// When it was last changed, `None` without one.
    modified: Option<SystemTime>,

    /// When it was last looked at.
    looked: Instant,
}

impl Watch {
    /// Watches the file at `path` from now on.
    pub fn new(path: &Path) -> Self {
        Self {
            path: path.to_owned(),
            modified: modified(path),
            looked: Instant::now(),
        }
    }

    /// Whether the file has changed since this last said so, looking once in a while.
    pub fn changed(&mut self) -> bool {
        if self.looked.elapsed() < WATCH_EVERY {
            return false;
        }
        self.looked = Instant::now();
        let modified = modified(&self.path);
        modified != std::mem::replace(&mut self.modified, modified)
    }
}

/// When the file at `path` was last changed.
fn modified(path: &Path) -> Option<SystemTime> {
    fs::metadata(path).and_then(|file| file.modified()).ok()
}

/// Where the database goes: `$XDG_DATA_HOME/nitidus/mail.db`, else under `~/.local/share`.
pub fn default_database() -> PathBuf {
    home_dir("XDG_DATA_HOME", ".local/share").join("nitidus/mail.db")
}

/// The directory `variable` names, else `fallback` in the home directory.
fn home_dir(variable: &str, fallback: &str) -> PathBuf {
    let named = env::var_os(variable)
        .map(PathBuf::from)
        .filter(|dir| dir.is_absolute());
    named.unwrap_or_else(|| home().join(fallback))
}

/// The home directory, empty when `$HOME` isn't set.
fn home() -> PathBuf {
    PathBuf::from(env::var_os("HOME").unwrap_or_default())
}

#[cfg(test)]
mod tests {
    use indoc::indoc;
    use tempfile::TempDir;

    use super::*;

    /// The settings `text` gives.
    fn settings(text: &str) -> Result<Settings> {
        let dir = TempDir::new().expect("a temporary directory");
        let path = dir.path().join("config.toml");
        fs::write(&path, text).expect("written");
        Settings::load(&path)
    }

    #[test]
    fn the_settings_in_the_readme_are_ones_it_takes() {
        let readme = include_str!("../README.md");
        let mut examples: Vec<&str> = readme
            .split("```toml")
            .skip(1)
            .filter_map(|rest| rest.split("```").next())
            .collect();
        // As the README says, the accounts go below settings without a table.
        examples.reverse();

        let settings = settings(&examples.concat()).expect("settings");

        assert_eq!((settings.rules.len(), settings.keys.len()), (1, 2));
        let accounts: Vec<_> = settings.accounts.names().collect();
        assert_eq!(accounts, [("fastmail", true)]);
    }

    #[test]
    fn a_mistake_is_placed_by_its_line_without_quoting_it() {
        let error = settings("[accounts.a]\nimap.sasl.plain.password.raw = \"hunter2\n")
            .expect_err("a refusal");

        let error = format!("{error:#}");
        assert!(
            error.contains("line 2: ") && !error.contains("hunter2"),
            "{error}"
        );
    }

    #[test]
    fn what_the_file_leaves_out_keeps_its_default() {
        let settings = settings(indoc! {r#"
            [list]
            reader = "beside"

            [[views]]
            name = "From Ada"
            query = "from:ada"
        "#})
        .expect("settings");

        assert_eq!(settings.list.reader, ReaderPlace::Beside);
        assert!(settings.list.bundles);
        assert_eq!(settings.undo.seconds, 5);
        assert_eq!(settings.views.map(|views| views.len()), Some(1));
    }

    #[test]
    fn a_misspelled_setting_is_named_with_its_file() {
        let error = settings("[undo]\nsecond = 3\n").expect_err("a refusal");

        let error = format!("{error:#}");
        assert!(
            error.contains("second") && error.contains("config.toml"),
            "{error}"
        );
    }

    #[test]
    fn a_sender_that_is_no_address_is_named() {
        let error = settings("[senders]\nhome = [\"a@x.test\", \"Ada\"]\n").expect_err("a refusal");

        assert!(format!("{error:#}").contains("\"Ada\""), "{error:#}");
    }

    #[test]
    fn no_file_means_the_defaults() {
        let settings = Settings::load(Path::new("/nonexistent/config.toml")).expect("defaults");

        assert_eq!(settings.sync.check_every(), Duration::from_secs(30));
    }
}
