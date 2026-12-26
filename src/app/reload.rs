//! Taking up changes to the settings file while running.

use anyhow::Result;

use super::{App, keymap};
use crate::settings::{ReaderPlace, Settings};
use crate::terminal;
use crate::ui::sidebar::View;
use crate::ui::theme::{self, theme};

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
        }
        if self.settings.views != old.views {
            let views = self.settings.views.as_ref();
            let views = views.map_or_else(View::standard, |views| View::all(views));
            let was_open = self.sidebar.view().is_some();
            self.sidebar.set_views(views);
            if was_open {
                self.open_mailbox();
            }
        }
        self.show_list();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::super::tests::app;
    use crate::cli::ThemeChoice;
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
