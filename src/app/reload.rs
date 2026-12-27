//! Taking up changes to the settings file while running.

use anyhow::Result;

use super::{App, keymap};
use crate::settings::{ReaderPlace, Settings};
use crate::terminal;
use crate::ui::sidebar::View;
use crate::ui::theme::{self, theme};
use crate::worker::{AccountSpec, Request};

impl App {
    /// Reads the settings again when their file has changed. With a mistake in it, the old ones
    /// stay and the mistake is shown.
    pub(super) fn reload_when_changed(&mut self) {
        if !self.watch.changed() {
            return;
        }
        match self.reload() {
            Ok(()) => {
                terminal::paint(theme().bg);
                self.info("Settings read again");
            }
            Err(error) => self.error(format!("Settings not changed: {error:#}")),
        }
    }

    /// Reads the settings and applies what differs, so what a key changed since stays otherwise.
    fn reload(&mut self) -> Result<()> {
        let mut new = Settings::load(&self.settings.path)?;
        keymap::customize(new.key_style, &new.keys)?;
        new.picked_theme = self.settings.picked_theme;
        theme::set(new.palette());
        let old = std::mem::replace(&mut self.settings, new);
        if self.settings.list != old.list {
            self.list.set_up(self.settings.list);
            self.stacked = self.settings.list.reader == ReaderPlace::Below;
            self.sidebar_place = self.settings.list.sidebar;
        }
        if self.settings.views != old.views {
            self.take_up_views();
        }
        if self.settings.read.images != old.read.images {
            self.set_up_pictures();
        }
        self.take_up_accounts();
        self.take_up_calendars();
        self.show_list();
        Ok(())
    }

    /// Shows the views the settings hold now, opening the one shown again.
    fn take_up_views(&mut self) {
        let views = self.settings.views.as_ref();
        let views = views.map_or_else(View::standard, |views| View::all(views));
        let was_open = self.sidebar.view().is_some();
        self.sidebar.set_views(views);
        if was_open {
            self.open_mailbox();
        }
    }

    /// Goes by the accounts the settings hold now. The open one is connected to again only when it
    /// is written differently, as that may ask for a password.
    fn take_up_accounts(&mut self) {
        let new = self.accounts.clone().with_own(&self.settings.accounts);
        let old = std::mem::replace(&mut self.accounts, new);
        if self.open_default_account() {
            return;
        }
        let name = self.sidebar.account.clone();
        if old.agree_on(&name, &self.accounts) {
            return;
        }
        let spec = AccountSpec {
            accounts: self.accounts.clone(),
            account: self.account.clone(),
            database: self.database.clone(),
        };
        self.worker.reopen(&spec);
        self.request("Loading mailboxes", Request::Mailboxes);
        if self.opened.is_some() {
            self.refresh();
        }
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::super::App;
    use super::super::tests::{app, screen, settings, settle, spec_of};
    use crate::cli::ThemeChoice;
    use crate::mail::{Accounts, OwnAccounts};
    use crate::ui::theme::{DARK, LIGHT, theme};

    #[test]
    fn a_change_is_taken_up_and_a_mistake_is_not() {
        let (dir, mut app) = app();
        let path = dir.path().join("settings.toml");
        app.settings.path.clone_from(&path);
        let views = "[[views]]\nname = \"Ada\"\nquery = \"from:ada\"\n";
        fs::write(&path, format!("[list]\nreader = \"beside\"\n\n{views}")).expect("written");
        app.reload().expect("settings");

        fs::write(&path, "[lists]\n").expect("written");
        let mistake = app.reload();

        assert!(!app.stacked && mistake.is_err());
        assert_eq!(app.sidebar.view_names().collect::<Vec<_>>(), ["Ada"]);
    }

    #[test]
    fn the_open_account_is_read_again_from_where_the_settings_now_say() {
        let (dir, mut app) = app();
        let path = dir.path().join("config.toml");
        app.settings.path.clone_from(&path);
        app.accounts = Accounts::Own(OwnAccounts::default());
        app.reload().expect("settings");
        settle(&mut app);
        let before = app.list.len();

        let text = fs::read_to_string(&path).expect("the config");
        let mut config: toml::Table = toml::from_str(&text).expect("a table");
        let work = config["accounts"]["work"]["maildir"].clone();
        config["accounts"]["demo"]["maildir"] = work;
        fs::write(&path, config.to_string()).expect("written");
        app.reload().expect("settings");
        settle(&mut app);

        assert!(before > 0 && app.list.len() != before, "{before} before");
        assert!(app.notice.is_none());
    }

    #[test]
    fn a_change_to_another_account_leaves_the_connection_alone() {
        let (dir, mut app) = app();
        let path = dir.path().join("config.toml");
        app.settings.path.clone_from(&path);
        app.accounts = Accounts::Own(OwnAccounts::default());
        app.reload().expect("settings");
        settle(&mut app);

        let text = fs::read_to_string(&path).expect("the config");
        fs::write(&path, format!("{text}\n[accounts.club]\n")).expect("written");
        app.reload().expect("settings");

        assert!(app.pending.is_empty());
        app.list_accounts();
        let screen = screen(&mut app);
        assert!(
            screen.contains("Switch account") && screen.contains("club"),
            "{screen}"
        );
    }

    #[test]
    fn a_config_that_cannot_be_read_is_explained_until_it_is_put_right() {
        let (dir, mended) = app();
        let path = dir.path().join("config.toml");
        let text = fs::read_to_string(&path).expect("the config");
        fs::write(&path, "[accounts.old]\nbackend.type = \"imap\"\n").expect("written");
        let mut spec = spec_of(&mended);
        spec.account = None;
        let mut app = App::new(&spec, settings(), None);
        settle(&mut app);
        let broken = screen(&mut app);

        fs::write(&path, text).expect("written");
        app.last_check = None;
        app.check_when_due();
        settle(&mut app);

        let explained = broken.contains("Couldn't load mail") && !broken.contains("Loading");
        assert!(explained && broken.contains("no account"), "{broken}");
        assert_eq!(app.sidebar.account, "demo");
        assert!(app.list.len() > 0 && app.list.trouble.is_none());
    }

    #[test]
    fn the_theme_changes_unless_the_command_line_picked_one() {
        let (dir, mut app) = app();
        app.settings.path = dir.path().join("settings.toml");
        fs::write(&app.settings.path, "theme = \"light\"\n").expect("written");

        app.reload().expect("settings");
        let changed = theme().bg;
        app.settings.picked_theme = Some(ThemeChoice::Dark);
        app.reload().expect("settings");

        assert_eq!((changed, theme().bg), (LIGHT.bg, DARK.bg));
    }
}
