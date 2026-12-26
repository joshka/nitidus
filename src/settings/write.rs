//! Changing one setting in the file, leaving the rest of it as the user wrote it.

use std::fs;
use std::io::Write as _;
use std::ops::Range;
use std::path::Path;

use anyhow::{Context as _, Result, bail};
use tempfile::NamedTempFile;

use super::{Settings, without_source};
use crate::cli::ThemeChoice;

impl Settings {
    /// Writes `theme` to the settings file and goes by it, in place of any the command line picked.
    pub fn keep_theme(&mut self, theme: ThemeChoice) -> Result<()> {
        let path = &self.path;
        let text = if path.exists() {
            fs::read_to_string(path).with_context(|| format!("read {}", path.display()))?
        } else {
            String::new()
        };
        let text = with_theme(&text, &theme.name())
            .with_context(|| format!("set the theme in {}", path.display()))?;
        replace(path, &text).with_context(|| format!("write {}", path.display()))?;
        self.theme = Some(theme);
        self.picked_theme = None;
        Ok(())
    }
}

/// The settings `text` with its theme set to `name`: on the line that has one, else on a new first
/// line, as a key after a table would belong to it. Refused when that would change anything else.
fn with_theme(text: &str, name: &str) -> Result<String> {
    let mut wanted = parse(text)?;
    wanted.insert("theme".to_owned(), name.into());
    let setting = format!("theme = \"{name}\"");
    let new = match theme_line(text) {
        Some(at) => {
            let line = text[at.clone()].trim_end();
            let comment = line
                .find('#')
                .map_or_default(|at| format!(" {}", &line[at..]));
            let end = at.start + line.len();
            format!("{}{setting}{comment}{}", &text[..at.start], &text[end..])
        }
        None => format!("{setting}\n{text}"),
    };
    if parse(&new)? != wanted {
        bail!("it is written in a way nitidus can't change; set theme = \"{name}\" by hand");
    }
    Ok(new)
}

/// Where in `text` the line setting the theme is, above the first table.
fn theme_line(text: &str) -> Option<Range<usize>> {
    let mut start = 0;
    let top = text
        .split_inclusive('\n')
        .take_while(|line| !line.trim_start().starts_with('['));
    for line in top {
        let end = start + line.len();
        if sets_theme(line) {
            return Some(start..end);
        }
        start = end;
    }
    None
}

/// Whether `line` sets the theme.
fn sets_theme(line: &str) -> bool {
    line.split_once('=')
        .is_some_and(|(key, _)| key.trim() == "theme")
}

/// The settings `text` as a table.
fn parse(text: &str) -> Result<toml::Table> {
    toml::from_str(text).map_err(|error| without_source(&error, text))
}

/// Replaces the file at `path`, or the one a link there leads to, in one step, so its accounts
/// can't be lost halfway. It keeps its permissions; a new one is only the user's to read.
fn replace(path: &Path, text: &str) -> Result<()> {
    let path = fs::canonicalize(path).unwrap_or_else(|_| path.to_owned());
    let dir = path.parent().context("no directory to write it in")?;
    fs::create_dir_all(dir)?;
    let mut file = NamedTempFile::new_in(dir)?;
    file.write_all(text.as_bytes())?;
    if let Ok(old) = fs::metadata(&path) {
        file.as_file().set_permissions(old.permissions())?;
    }
    file.as_file().sync_all()?;
    file.persist(&path)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use rstest::rstest;
    use tempfile::TempDir;

    use super::*;

    #[rstest]
    #[case::no_file("", "theme = \"nord\"\n")]
    #[case::only_tables(
        "# mine\n[list]\nreader = \"below\"\n",
        "theme = \"nord\"\n# mine\n[list]\nreader = \"below\"\n"
    )]
    #[case::there_with_a_comment(
        "mouse = \"on\"\ntheme   = \"dark\"   # night\n\n[undo]\nseconds = 9\n",
        "mouse = \"on\"\ntheme = \"nord\" # night\n\n[undo]\nseconds = 9\n"
    )]
    #[case::the_same_line_commented_out_above(
        "# theme = \"dark\"\ntheme = \"dark\"\n",
        "# theme = \"dark\"\ntheme = \"nord\"\n"
    )]
    #[case::no_line_break_at_the_end("theme = \"dark\"", "theme = \"nord\"")]
    #[case::a_theme_of_something_else(
        "[accounts.a]\ntheme = \"x\"\n",
        "theme = \"nord\"\n[accounts.a]\ntheme = \"x\"\n"
    )]
    fn only_the_theme_changes(#[case] before: &str, #[case] after: &str) {
        assert_eq!(with_theme(before, "nord").expect("a theme"), after);
    }

    #[rstest]
    #[case::mistake("theme = \n")]
    #[case::inside_a_text("note = '''\ntheme = 1\n'''\n")]
    fn a_file_it_cannot_change_safely_is_refused(#[case] text: &str) {
        assert!(with_theme(text, "nord").is_err());
    }

    #[cfg(unix)]
    #[test]
    fn a_linked_file_stays_linked_and_as_private() {
        use std::os::unix::fs::{PermissionsExt as _, symlink};
        let dir = TempDir::new().expect("a temporary directory");
        let (real, link) = (dir.path().join("real.toml"), dir.path().join("config.toml"));
        fs::write(&real, "mouse = \"off\"\n").expect("written");
        fs::set_permissions(&real, fs::Permissions::from_mode(0o640)).expect("permissions");
        symlink(&real, &link).expect("a link");
        let mut settings = Settings::load(&link).expect("settings");

        settings.keep_theme(ThemeChoice::Nord).expect("kept");

        let mode = fs::metadata(&real).expect("the file").permissions().mode();
        let linked = fs::symlink_metadata(&link).expect("the link").is_symlink();
        let kept = Settings::load(&link).expect("settings").theme;
        assert_eq!((mode & 0o777, linked), (0o640, true));
        assert_eq!(kept, Some(ThemeChoice::Nord));
    }
}
