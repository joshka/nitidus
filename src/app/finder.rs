//! One box for everything: commands by name, mailboxes and views to go to, people to write to or
//! hear from, and a search for whatever was typed.

use jiff::ZonedDateTime;
use ratatui::crossterm::event::KeyEvent;

use super::action::Action;
use super::go::Target;
use super::masked::MaskedCommand;
use super::overlay::Overlay;
use super::{App, Awaiting, keymap};
use crate::mail::{Address, ComposeKind, Contact, Draft};
use crate::model::EVERYWHERE;
use crate::ui::overlay::{Outcome, Picker};

/// The most people offered, each to write to and to hear from.
const PEOPLE: usize = 3;

/// Something found in the box.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Found {
    /// A command to run.
    Command(Action),

    /// A mailbox or view to open.
    Place(Target),

    /// Someone to write to, as a header holds them.
    Person(String),

    /// A search to make.
    Search(String),

    /// The address book.
    Contacts,

    /// Someone in it, to see how to reach them.
    Contact(Contact),

    /// Text to copy, and what it is called.
    Copy(&'static str, String),

    /// What is coming up.
    Calendar,

    /// An event to make, today to begin with.
    NewEvent,

    /// A task to add.
    NewTask,

    /// Something to do with masked addresses.
    Masked(MaskedCommand),
}

impl App {
    /// Shows every command and place, to find by typing.
    pub(super) fn open_finder(&mut self) {
        let commands = keymap::commands().into_iter();
        let commands = commands.map(|(label, action)| (label, Found::Command(action)));
        let picker = Picker::new(
            "Find a command, mailbox, person or message",
            commands
                .chain(self.contacts_command())
                .chain(self.calendar_commands())
                .chain(self.masked_commands())
                .chain(self.places())
                .collect(),
        );
        self.overlay = Some(Overlay::Finder(picker));
    }

    /// The mailboxes and views.
    fn places(&self) -> Vec<(String, Found)> {
        let mailboxes = self.sidebar.mailboxes().iter();
        let mailboxes = mailboxes.map(|mailbox| {
            let target = Target::Mailbox(mailbox.id.clone());
            (format!("Go to {}", mailbox.label()), Found::Place(target))
        });
        let views = self.sidebar.view_names().enumerate();
        let views = views.map(|(index, name)| {
            let target = Target::View(index);
            (format!("Go to {name}"), Found::Place(target))
        });
        mailboxes.chain(views).collect()
    }

    /// A key for the box, which does what was chosen.
    pub(super) fn on_finder_key(&mut self, mut picker: Picker<Found>, key: KeyEvent) {
        let typed = picker.typed().to_owned();
        match picker.handle(key) {
            Outcome::Open => {
                if picker.typed() != typed {
                    let offered = self.offers(picker.typed());
                    picker.offer(offered);
                }
                self.overlay = Some(Overlay::Finder(picker));
            }
            Outcome::Cancelled => {}
            Outcome::Done(found) => self.act_on(found),
        }
    }

    /// The people `typed` could mean, and the searches for it.
    fn offers(&mut self, typed: &str) -> Vec<(String, Found)> {
        if typed.is_empty() {
            return Vec::new();
        }
        let mut people = self.people(typed);
        people.truncate(PEOPLE);
        let write = people.iter().map(write_to);
        let hear = people.iter().map(mail_from);
        let look_up = self.contacts_meant(typed);
        write
            .chain(hear)
            .chain(look_up)
            .chain(searches(typed))
            .collect()
    }

    /// Does what was found.
    pub(super) fn act_on(&mut self, found: Found) {
        match found {
            Found::Command(action) => self.perform(action),
            Found::Place(target) => self.go_to(target),
            Found::Person(address) => {
                let ticket = self.ask_for_draft(ComposeKind::New);
                self.awaiting.insert(ticket, Awaiting::LetterTo(address));
            }
            Found::Search(search) => self.search_for(search),
            Found::Contacts => self.open_contacts(),
            Found::Contact(contact) => self.show_contact(&contact),
            Found::Copy(name, text) => self.copy(name, &text),
            Found::Calendar => self.open_agenda(),
            Found::NewEvent => self.new_event(ZonedDateTime::now().date()),
            Found::NewTask => self.new_task(),
            Found::Masked(command) => self.masked_command(command),
        }
    }

    /// The template of a message to someone already picked arrived: on to writing it.
    pub(super) fn letter_ready(&mut self, address: &str, mut draft: Draft) {
        draft.to = vec![address.to_owned()];
        self.draft_ready(draft);
    }
}

/// Writing to `person`.
pub(super) fn write_to(person: &Address) -> (String, Found) {
    let label = format!("Write to {}", named(person));
    (label, Found::Person(person.written()))
}

/// Finding what `person` sent.
pub(super) fn mail_from(person: &Address) -> (String, Found) {
    let label = format!("Mail from {}", named(person));
    let address = person.email.replace('"', "");
    let search = format!("{EVERYWHERE} from:\"{address}\"");
    (label, Found::Search(search))
}

/// Searching for `typed` here and everywhere.
fn searches(typed: &str) -> [(String, Found); 2] {
    let everywhere = format!("{EVERYWHERE} {typed}");
    [
        (
            format!("Search here for {typed}"),
            Found::Search(typed.to_owned()),
        ),
        (
            format!("Search every mailbox for {typed}"),
            Found::Search(everywhere),
        ),
    ]
}

/// `person` by name and address, as two people may share a name.
fn named(person: &Address) -> String {
    match &person.name {
        Some(name) => format!("{name}  {}", person.email),
        None => person.email.clone(),
    }
}

#[cfg(test)]
mod tests {
    use ratatui::crossterm::event::{KeyCode, KeyModifiers};
    use rstest::rstest;

    use super::super::tests::{app, press, screen, settle};
    use super::*;
    use crate::mail::Role;
    use crate::model::Query;

    /// Types `text` in the box, moves down `rows`, and chooses.
    fn choose(app: &mut App, text: &str, rows: usize) {
        app.on_key(KeyEvent::new(KeyCode::Char('k'), KeyModifiers::CONTROL));
        press(app, text);
        for _ in 0..rows {
            app.on_key(KeyEvent::from(KeyCode::Down));
        }
        app.on_key(KeyEvent::from(KeyCode::Enter));
        settle(app);
    }

    #[test]
    fn a_command_is_run() {
        let (_dir, mut app) = app();

        choose(&mut app, "one line", 0);

        assert!(app.search.is_none(), "not a search");
        assert!(app.notice.is_some(), "{}", screen(&mut app));
    }

    #[test]
    fn a_mailbox_is_opened() {
        let (_dir, mut app) = app();

        choose(&mut app, "go to sent", 0);

        assert!(app.in_role(Role::Sent));
    }

    #[test]
    fn a_person_is_written_to_without_asking_again() {
        let (_dir, mut app) = app();

        choose(&mut app, "lovel", 0);

        let draft = &app.drafting.composer().expect("a draft").draft;
        assert_eq!(draft.to, ["Ada Lovelace <ada@analytical.test>"]);
        assert!(app.overlay.is_none() && app.drafting.take_edit_request());
    }

    #[rstest]
    #[case::from_someone("lovel", 1, "in:all from:\"ada@analytical.test\"")]
    #[case::here("engine's", 0, "engine's")]
    #[case::everywhere("engine's", 1, "in:all engine's")]
    fn what_was_typed_is_searched_for(
        #[case] text: &str,
        #[case] rows: usize,
        #[case] search: &str,
    ) {
        let (_dir, mut app) = app();

        choose(&mut app, text, rows);

        let made = app.search.as_ref().map(Query::text);
        assert_eq!(made, Some(search));
        assert!(app.list.len() > 0, "something is found");
    }

    #[test]
    fn what_is_offered_goes_when_the_text_does() {
        let (_dir, mut app) = app();
        app.on_key(KeyEvent::from(KeyCode::Char(':')));
        press(&mut app, "ada");
        let offered = screen(&mut app);

        app.on_key(KeyEvent::new(KeyCode::Char('u'), KeyModifiers::CONTROL));

        assert!(offered.contains("Write to Ada Lovelace"), "{offered}");
        assert!(!screen(&mut app).contains("Write to Ada"));
    }
}
