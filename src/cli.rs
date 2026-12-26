//! The command line: which account to open, the theme, and the demo.

use std::path::PathBuf;

use clap::{Args, Parser, Subcommand, ValueEnum};
use serde::Deserialize;

use crate::ui::theme::{self, Theme};

/// A terminal mail client on top of Himalaya.
#[derive(Debug, Parser)]
#[command(version, about)]
pub struct Cli {
    /// A Himalaya configuration file (repeatable), read instead of the accounts in nitidus's
    /// settings.
    #[arg(short, long = "config", value_name = "FILE")]
    pub config: Vec<PathBuf>,

    /// The account to open, the default one otherwise.
    #[arg(short, long)]
    pub account: Option<String>,

    /// The mailbox to open first.
    #[arg(short, long)]
    pub mailbox: Option<String>,

    /// Color theme; `auto`, the default, reads $COLORFGBG and falls back to dark.
    #[arg(long, value_enum)]
    pub theme: Option<ThemeChoice>,

    /// nitidus's own settings; ~/.config/nitidus/config.toml otherwise.
    #[arg(long, value_name = "FILE")]
    pub settings: Option<PathBuf>,

    /// What to run instead of the configured account.
    #[command(subcommand)]
    pub command: Option<CliCommand>,
}

/// The subcommands.
#[derive(Debug, Subcommand)]
pub enum CliCommand {
    /// Open fake accounts, no login needed.
    Demo(DemoArgs),

    /// Send what is due from every account and exit, for a scheduler to run while nitidus is
    /// closed.
    Send,
}

/// How the demo runs.
#[derive(Debug, Args)]
pub struct DemoArgs {
    /// Where to write the fake accounts; a temporary directory otherwise.
    #[arg(long)]
    pub dir: Option<PathBuf>,

    /// Seed a pimdir store instead of Maildir (writes stay queued: no sync engine runs).
    #[arg(long)]
    pub pimdir: bool,

    /// Write the accounts and print the config path without starting the UI, to point another
    /// client at the same mail.
    #[arg(long, requires = "dir")]
    pub setup_only: bool,
}

/// The theme the user asked for.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, ValueEnum)]
#[serde(rename_all = "kebab-case")]
pub enum ThemeChoice {
    /// Light when `$COLORFGBG` says the terminal is light, dark otherwise.
    Auto,

    /// The dark palette.
    Dark,

    /// The light palette.
    Light,

    /// Soft pastels on blue-grey.
    Catppuccin,

    /// The same family, light.
    CatppuccinLatte,

    /// Warm and earthy.
    Gruvbox,

    /// Cool and muted.
    Nord,
}

impl ThemeChoice {
    /// The palette this choice resolves to.
    pub fn resolve(self) -> Theme {
        match self {
            Self::Light => theme::LIGHT,
            Self::Auto if terminal_is_light() => theme::LIGHT,
            Self::Dark | Self::Auto => theme::DARK,
            Self::Catppuccin => theme::CATPPUCCIN,
            Self::CatppuccinLatte => theme::LATTE,
            Self::Gruvbox => theme::GRUVBOX,
            Self::Nord => theme::NORD,
        }
    }

    /// The name the command line and the settings know it by.
    pub fn name(self) -> String {
        self.to_possible_value()
            .map_or_default(|value| value.get_name().to_owned())
    }

    /// Its name and what it looks like, to pick it by.
    pub fn label(self) -> String {
        let help = match self {
            Self::Auto => "follows the terminal",
            Self::Dark => "nitidus's own",
            Self::Light => "nitidus's own, light",
            Self::Catppuccin => "soft pastels",
            Self::CatppuccinLatte => "soft pastels, light",
            Self::Gruvbox => "warm and earthy",
            Self::Nord => "cool and muted",
        };
        format!("{:<18}{help}", self.name())
    }
}

/// Whether `$COLORFGBG` ("fg;bg") names a light background: color 7, or 9 to 15.
fn terminal_is_light() -> bool {
    let value = std::env::var("COLORFGBG").unwrap_or_default();
    let background = value
        .rsplit(';')
        .next()
        .and_then(|bg| bg.parse::<u8>().ok());
    background.is_some_and(|bg| bg == 7 || bg >= 9)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_demo_takes_its_own_flags() {
        let cli = Cli::try_parse_from(["nitidus", "--theme", "light", "demo", "--pimdir"])
            .expect("valid arguments");

        assert!(matches!(
            cli.command,
            Some(CliCommand::Demo(DemoArgs {
                pimdir: true,
                setup_only: false,
                ..
            }))
        ));
        assert_eq!(
            cli.theme.map(|theme| theme.resolve().bg),
            Some(theme::LIGHT.bg)
        );
    }

    #[test]
    fn setup_only_needs_a_directory_to_leave_the_accounts_in() {
        let error =
            Cli::try_parse_from(["nitidus", "demo", "--setup-only"]).expect_err("a refusal");

        assert_eq!(
            error.kind(),
            clap::error::ErrorKind::MissingRequiredArgument
        );
    }
}
