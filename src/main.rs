//! nitidus: a terminal mail client on top of Himalaya.
//!
//! The pieces, in the order a key press travels:
//!
//! - [`cli`] and [`settings`] pick the account and how it looks, or [`demo`] builds fake accounts.
//! - [`app`] owns the screen state, maps keys to actions through its keymap, and turns actions into
//!   requests.
//! - [`model`] holds the mailboxes as the user sees them, over the copy [`store`] keeps on disk.
//! - [`worker`] runs requests on threads of their own, each over a [`mail`] session, which runs
//!   Himalaya's commands in-process and decodes their JSON.
//! - [`calendar`] lists and changes events and tasks on a thread of its own, over a server of its
//!   own.
//! - [`picture`] decodes the images in mail, and [`web`] fetches those the user asks for.
//! - [`ui`] holds the components, each owning its state and drawing itself.
//! - [`system`] and [`terminal`] are the edges: the editor, the opener, and the terminal itself.

mod app;
mod calendar;
mod cli;
mod demo;
mod mail;
mod model;
mod picture;
mod settings;
mod store;
mod system;
mod terminal;
mod ui;
mod web;
mod worker;

use anyhow::{Result, bail};
use clap::Parser;

use crate::cli::{Cli, CliCommand, DemoArgs};
use crate::demo::{Demo, Store};
use crate::mail::Accounts;
use crate::settings::Settings;
use crate::worker::AccountSpec;

fn main() -> Result<()> {
    let cli = Cli::parse();
    match cli.command {
        Some(CliCommand::Demo(ref args)) => run_demo(&cli, args),
        None => {
            let settings = own_settings(&cli)?;
            run(&configured(&cli, &settings).named(), settings, &cli)
        }
        Some(CliCommand::Send) => {
            let settings = own_settings(&cli)?;
            send(&configured(&cli, &settings))
        }
    }
}

/// The user's settings.
fn own_settings(cli: &Cli) -> Result<Settings> {
    let path = cli.settings.clone().unwrap_or_else(Settings::default_path);
    Settings::load(&path)
}

/// The account the command line names, with the user's own database.
fn configured(cli: &Cli, settings: &Settings) -> AccountSpec {
    AccountSpec {
        accounts: Accounts::Files(cli.config.clone()).with_own(&settings.accounts),
        account: cli.account.clone(),
        database: Some(settings::default_database()),
    }
}

/// Sends what is due from every account, without a screen. Quiet when all is well, so a scheduler
/// only has problems to report.
fn send(account: &AccountSpec) -> Result<()> {
    let cleared = worker::clear(account, None)?;
    if cleared.problems.is_empty() {
        Ok(())
    } else {
        bail!("{}", cleared.problems.join("\n"))
    }
}

/// Builds the demo accounts and runs on them, or prints their config path for another client. The
/// user's own settings are left out, so a demo looks the same everywhere.
fn run_demo(cli: &Cli, args: &DemoArgs) -> Result<()> {
    let store = if args.pimdir {
        Store::Pimdir
    } else {
        Store::Maildir
    };
    let demo = Demo::create(args.dir.clone(), store)?;
    if args.setup_only {
        print_config_path(&demo);
        return Ok(());
    }
    let settings = cli.settings.as_deref().map(Settings::load);
    let mut settings = settings.transpose()?.unwrap_or_else(|| Settings {
        path: demo.config.with_file_name("settings.toml"),
        ..Settings::default()
    });
    settings.calendar = Some(demo::calendars()?);
    run(&demo.account(cli.account.clone()), settings, cli)
}

/// Prints the demo's config path, the only thing nitidus ever prints.
#[expect(
    clippy::print_stdout,
    reason = "--setup-only answers on stdout for scripts to read"
)]
fn print_config_path(demo: &Demo) {
    println!("{}", demo.config.display());
}

/// Runs the app on `account`, opening the mailbox the command line names first.
fn run(account: &AccountSpec, mut settings: Settings, cli: &Cli) -> Result<()> {
    settings.picked_theme = cli.theme;
    ui::theme::set(settings.palette());
    app::use_keys(settings.key_style, &settings.keys)?;
    let app = app::App::new(account, settings, cli.mailbox.clone());
    let left = terminal::run(ui::theme().bg, |terminal| app.run(terminal))?;
    if let Some(left) = left {
        say_afterwards(&left);
    }
    Ok(())
}

/// Says something once the terminal is the shell's again.
#[expect(
    clippy::print_stderr,
    reason = "the screen is gone, and unsent mail must not go unmentioned"
)]
fn say_afterwards(text: &str) {
    eprintln!("{text}");
}
