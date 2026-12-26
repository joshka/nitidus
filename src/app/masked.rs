//! Masked addresses: making one to give a site, and shutting off one that gets junk. The box that
//! finds commands offers this only where the account has them.

use ratatui::crossterm::event::KeyEvent;

use super::App;
use super::finder::Found;
use super::overlay::{Overlay, PromptFor};
use crate::mail::{MaskedAddress, MaskedState};
use crate::model::EVERYWHERE;
use crate::system;
use crate::ui::overlay::{Outcome, Picker, Prompt};
use crate::worker::Request;

/// Whether the account has masked addresses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Masks {
    /// It has.
    Offered,

    /// It hasn't, or hasn't said so yet.
    Missing,
}

/// What the box that finds commands offers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MaskedCommand {
    /// Make an address.
    New,

    /// List those there are.
    List,
}

/// What to do with an address.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MaskedChoice {
    /// Copy it to the clipboard.
    Copy,

    /// Search for the mail sent to it.
    Search,

    /// Have the server treat its mail this way.
    Set(MaskedState),
}

impl App {
    /// The commands for masked addresses, none where the account has no such thing.
    pub(super) fn masked_commands(&self) -> Vec<(String, Found)> {
        if self.masks == Masks::Missing {
            return Vec::new();
        }
        let commands = [
            ("New masked address", MaskedCommand::New),
            ("Masked addresses", MaskedCommand::List),
        ];
        let commands = commands.into_iter();
        commands
            .map(|(name, command)| (name.to_owned(), Found::Masked(command)))
            .collect()
    }

    /// Does one of the commands.
    pub(super) fn masked_command(&mut self, command: MaskedCommand) {
        match command {
            MaskedCommand::New => {
                let prompt = Prompt::new("New masked address", "", "What it is for");
                self.overlay = Some(Overlay::Prompt(prompt, PromptFor::MaskedAddress));
            }
            MaskedCommand::List => {
                self.request("Reading masked addresses", Request::MaskedAddresses);
            }
        }
    }

    /// Asks the server for an address for what `description` says.
    pub(super) fn make_masked(&mut self, description: &str) {
        let description = description.trim().to_owned();
        self.request("Making an address", Request::MakeMasked(description));
    }

    /// An address was made: copy it, to be pasted where it is for.
    pub(super) fn masked_made(&mut self, address: &MaskedAddress) {
        let email = &address.email;
        self.info(match system::copy(email) {
            Ok(()) => format!("Made and copied {email}"),
            Err(error) => format!("Made {email}, but couldn't copy it: {error:#}"),
        });
    }

    /// The addresses arrived: list them, starting at the one the message shown was sent to.
    pub(super) fn pick_masked(&mut self, addresses: Vec<MaskedAddress>) {
        if self.overlay.is_some() {
            return;
        }
        if addresses.is_empty() {
            self.info("No masked addresses yet");
            return;
        }
        let shown = self.reader.message().map(|message| &message.headers);
        let sent_to: Vec<_> = shown
            .into_iter()
            .flat_map(|headers| headers.to.iter().chain(&headers.cc))
            .map(|address| address.email.to_lowercase())
            .collect();
        let items = addresses
            .into_iter()
            .map(|address| (label(&address), address));
        let picker = Picker::new("Masked addresses", items.collect())
            .starting_at(|address| sent_to.contains(&address.email.to_lowercase()));
        self.overlay = Some(Overlay::Masked(picker));
    }

    /// A key for the list of addresses.
    pub(super) fn on_masked_key(&mut self, mut picker: Picker<MaskedAddress>, key: KeyEvent) {
        match picker.handle(key) {
            Outcome::Open => self.overlay = Some(Overlay::Masked(picker)),
            Outcome::Cancelled => {}
            Outcome::Done(address) => {
                let choices = Picker::new(address.email.clone(), choices(&address));
                self.overlay = Some(Overlay::MaskedChoice(choices, address));
            }
        }
    }

    /// A key for the list of what to do with `address`.
    pub(super) fn on_masked_choice_key(
        &mut self,
        mut picker: Picker<MaskedChoice>,
        address: MaskedAddress,
        key: KeyEvent,
    ) {
        match picker.handle(key) {
            Outcome::Open => self.overlay = Some(Overlay::MaskedChoice(picker, address)),
            Outcome::Cancelled => {}
            Outcome::Done(MaskedChoice::Copy) => self.copy("address", &address.email),
            Outcome::Done(MaskedChoice::Search) => {
                self.search_for(format!("{EVERYWHERE} to:\"{}\"", address.email));
            }
            Outcome::Done(MaskedChoice::Set(state)) => {
                self.request("Changing the address", Request::SetMasked(address, state));
            }
        }
    }

    /// An address was changed.
    pub(super) fn masked_set(&mut self, address: &MaskedAddress, state: MaskedState) {
        let email = &address.email;
        self.info(match state {
            MaskedState::Disabled => format!("Mail to {email} now goes to the trash"),
            MaskedState::Pending | MaskedState::Enabled => format!("Mail to {email} arrives again"),
            MaskedState::Deleted => format!("Mail to {email} now bounces"),
        });
    }
}

/// `address` as the list shows it: with what it is for, and whether its mail is stopped.
fn label(address: &MaskedAddress) -> String {
    let site = address.for_domain.trim_start_matches("https://");
    let purpose = [address.description.trim(), site];
    let purpose = purpose.into_iter().find(|text| !text.is_empty());
    let stopped = if address.state == MaskedState::Disabled {
        "stopped · "
    } else {
        ""
    };
    let email = &address.email;
    purpose.map_or_else(
        || format!("{stopped}{email}"),
        |purpose| format!("{stopped}{purpose} · {email}"),
    )
}

/// What can be done with `address`. Deleting it isn't offered, as mail to it would bounce.
fn choices(address: &MaskedAddress) -> Vec<(String, MaskedChoice)> {
    let (name, state) = match address.state {
        MaskedState::Pending | MaskedState::Enabled => (
            "Stop its mail, sending it to the trash",
            MaskedState::Disabled,
        ),
        MaskedState::Disabled | MaskedState::Deleted => {
            ("Let its mail arrive again", MaskedState::Enabled)
        }
    };
    let choices = [
        ("Copy it", MaskedChoice::Copy),
        ("Show the mail sent to it", MaskedChoice::Search),
        (name, MaskedChoice::Set(state)),
    ];
    let choices = choices.into_iter();
    choices
        .map(|(name, choice)| (name.to_owned(), choice))
        .collect()
}

#[cfg(test)]
mod tests {
    use ratatui::crossterm::event::KeyCode;
    use rstest::rstest;

    use super::super::tests::{app, press, screen};
    use super::*;

    /// An address for `description` or else the site `site`.
    fn address(description: &str, site: &str, state: MaskedState) -> MaskedAddress {
        MaskedAddress {
            id: description.to_owned(),
            email: "quiet.fox@mask.test".to_owned(),
            state,
            description: description.to_owned(),
            for_domain: site.to_owned(),
            last_message_at: None,
        }
    }

    #[rstest]
    #[case::described(
        "Shop",
        "https://x.test",
        MaskedState::Enabled,
        "Shop · quiet.fox@mask.test"
    )]
    #[case::by_site(
        "",
        "https://x.test",
        MaskedState::Pending,
        "x.test · quiet.fox@mask.test"
    )]
    #[case::stopped("", "", MaskedState::Disabled, "stopped · quiet.fox@mask.test")]
    fn an_address_is_listed_by_what_it_is_for(
        #[case] description: &str,
        #[case] site: &str,
        #[case] state: MaskedState,
        #[case] shown: &str,
    ) {
        assert_eq!(label(&address(description, site, state)), shown);
    }

    #[test]
    fn the_commands_show_only_where_the_account_has_them() {
        let (_dir, mut app) = app();
        press(&mut app, ":masked");
        let without = screen(&mut app);
        app.overlay = None;

        app.masks = Masks::Offered;
        press(&mut app, ":masked");
        let with = screen(&mut app);

        assert!(!without.contains("New masked address"), "{without}");
        assert!(with.contains("New masked address"), "{with}");
    }

    #[test]
    fn the_list_starts_at_the_address_the_message_was_sent_to() {
        let (_dir, mut app) = app();
        let shown = app.reader.message().expect("a message");
        let mut own = address("This one", "", MaskedState::Enabled);
        own.email = shown.headers.to[0].email.to_uppercase();
        let other = address("Another", "", MaskedState::Enabled);

        app.pick_masked(vec![other, own.clone()]);
        app.on_key(KeyEvent::from(KeyCode::Enter));

        let Some(Overlay::MaskedChoice(_, picked)) = &app.overlay else {
            panic!("no address picked");
        };
        assert_eq!(*picked, own);
    }
}
