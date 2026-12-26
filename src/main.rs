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
//! - [`ui`] holds the components, each owning its state and drawing itself.
//! - [`system`] and [`terminal`] are the edges: the editor, the opener, and the terminal itself.

mod app;
mod cli;
mod demo;
mod mail;
mod model;
mod settings;
mod store;
mod system;
mod terminal;
mod ui;
mod worker;

use anyhow::Result;
use clap::Parser;

use crate::cli::{Cli, CliCommand, DemoArgs, ThemeChoice};
use crate::demo::{Demo, Store};
use crate::settings::Settings;
use crate::worker::AccountSpec;

fn main() -> Result<()> {
    let cli = Cli::parse();
    match cli.command {
        Some(CliCommand::Demo(ref args)) => run_demo(&cli, args),
        None => {
            let path = cli.settings.clone().unwrap_or_else(Settings::default_path);
            let settings = Settings::load(&path)?;
            let account = AccountSpec {
                config: cli.config.clone(),
                account: cli.account.clone(),
                database: Some(settings::default_database()),
            };
            run(&account.named(), settings, &cli)
        }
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
    let settings = settings.transpose()?.unwrap_or_else(|| Settings {
        path: demo.config.with_file_name("settings.toml"),
        ..Settings::default()
    });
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
fn run(account: &AccountSpec, settings: Settings, cli: &Cli) -> Result<()> {
    let theme = cli.theme.or(settings.theme).unwrap_or(ThemeChoice::Auto);
    ui::theme::set(theme.resolve());
    app::use_keys(&settings.keys)?;
    let app = app::App::new(account, settings, cli.mailbox.clone());
    terminal::run(ui::theme().bg, |terminal| app.run(terminal))
}
