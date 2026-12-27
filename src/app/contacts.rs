//! The address book: finding someone in it, then writing to them, searching for their mail or
//! copying how to reach them. The box that finds commands offers this where there is one.

use ratatui::crossterm::event::KeyEvent;

use super::App;
use super::finder::{Found, mail_from, write_to};
use super::overlay::Overlay;
use crate::mail::{Address, Contact};
use crate::ui::overlay::{Outcome, Picker};

/// The most contacts the box offers for what is typed.
const OFFERED: usize = 3;

impl App {
    /// The command that opens the address book, none where there isn't one.
    pub(super) fn contacts_command(&self) -> Option<(String, Found)> {
        (!self.contacts.is_empty()).then(|| ("Contacts".to_owned(), Found::Contacts))
    }

    /// The contacts `typed` could mean, to look up.
    pub(super) fn contacts_meant(&self, typed: &str) -> Vec<(String, Found)> {
        let typed = typed.to_lowercase();
        let words: Vec<&str> = typed.split_whitespace().collect();
        let meant = self.contacts.iter().filter(|contact| {
            let label = label(contact).to_lowercase();
            words.iter().all(|word| label.contains(word))
        });
        meant
            .take(OFFERED)
            .map(|contact| {
                let label = format!("Look up {}", contact.title());
                (label, Found::Contact(contact.clone()))
            })
            .collect()
    }

    /// Lists the address book, starting at whoever sent the message shown.
    pub(super) fn open_contacts(&mut self) {
        let from = self.reader.message().map(|message| &message.headers.from);
        let senders: Vec<String> = from
            .into_iter()
            .flatten()
            .map(|sender| sender.email.clone())
            .collect();
        let contacts = self.contacts.iter();
        let items = contacts.map(|contact| (label(contact), Found::Contact(contact.clone())));
        let picker = Picker::new("Contacts", items.collect()).starting_at(|found| {
            let Found::Contact(contact) = found else {
                return false;
            };
            senders.iter().any(|sender| contact.has_address(sender))
        });
        self.overlay = Some(Overlay::Contacts(picker));
    }

    /// Shows how to reach `contact`, each way with what can be done with it.
    pub(super) fn show_contact(&mut self, contact: &Contact) {
        let title = match (&contact.name, &contact.organization) {
            (Some(name), Some(organization)) => format!("{name} · {organization}"),
            _ => contact.title().to_owned(),
        };
        self.overlay = Some(Overlay::Contacts(Picker::new(title, ways(contact))));
    }

    /// A key for the address book, or for one contact's list.
    pub(super) fn on_contacts_key(&mut self, mut picker: Picker<Found>, key: KeyEvent) {
        match picker.handle(key) {
            Outcome::Open => self.overlay = Some(Overlay::Contacts(picker)),
            Outcome::Cancelled => {}
            Outcome::Done(found) => self.act_on(found),
        }
    }

    /// The address book arrived. Without one on the server, what was kept stays.
    pub(super) fn contacts_read(&mut self, contacts: Option<Vec<Contact>>) {
        let Some(contacts) = contacts else {
            return;
        };
        if contacts != self.contacts {
            let kept = self.boxes.store.keep_contacts(&contacts);
            self.boxes.settle(kept);
            self.contacts = contacts;
        }
    }
}

/// `contact` as the list shows them. Typing also finds what doesn't fit on the row.
fn label(contact: &Contact) -> String {
    let title = contact.title();
    let more = contact.emails.iter().chain(&contact.organization);
    let more = more.chain(&contact.nicknames);
    let more = more.map(String::as_str).filter(|&text| text != title);
    let parts: Vec<&str> = std::iter::once(title).chain(more).collect();
    parts.join(" · ")
}

/// What can be done with each address and number of `contact`.
fn ways(contact: &Contact) -> Vec<(String, Found)> {
    let addresses: Vec<Address> = contact.addresses().collect();
    let unnamed = |address: &Address| Address {
        name: None,
        email: address.email.clone(),
    };
    let write = addresses.iter().map(|address| {
        let (label, _) = write_to(&unnamed(address));
        (label, Found::Person(address.written()))
    });
    let hear = addresses.iter().map(|address| mail_from(&unnamed(address)));
    let phones = contact.phones.iter().map(|phone| ("phone number", phone));
    let emails = contact.emails.iter().map(|email| ("address", email));
    let copy = phones
        .chain(emails)
        .map(|(name, text)| (format!("Copy {text}"), Found::Copy(name, text.clone())));
    write.chain(hear).chain(copy).collect()
}

#[cfg(test)]
mod tests {
    use insta::assert_snapshot;
    use ratatui::crossterm::event::KeyCode;

    use super::super::tests::{app, press, screen, settle};
    use super::*;

    /// A contact called `name` at `email`.
    fn contact(name: &str, email: &str) -> Contact {
        Contact {
            name: Some(name.to_owned()),
            organization: Some("Analytical".to_owned()),
            emails: vec![email.to_owned()],
            phones: vec!["+44 20 7946 0000".to_owned()],
            ..Contact::default()
        }
    }

    /// The address book of the tests, whose second entry wrote the message shown first.
    fn book() -> Vec<Contact> {
        let own = contact("Ada King", "ADA@analytical.test");
        vec![contact("Aaron", "aaron@x.test"), own]
    }

    #[test]
    fn the_address_book_is_offered_once_there_is_one() {
        let (_dir, mut app) = app();
        press(&mut app, ":contacts");
        let without = screen(&mut app);
        app.overlay = None;

        app.contacts_read(Some(book()));
        press(&mut app, ":contacts");
        let with = screen(&mut app);

        assert!(!without.contains("▌ Contacts"), "{without}");
        assert!(with.contains("▌ Contacts"), "{with}");
    }

    #[test]
    fn a_contact_never_heard_from_is_written_to() {
        let (_dir, mut app) = app();
        app.contacts_read(Some(book()));
        app.open_contacts();
        press(&mut app, "aaron");
        app.on_key(KeyEvent::from(KeyCode::Enter));

        app.on_key(KeyEvent::from(KeyCode::Enter));
        settle(&mut app);

        let draft = &app.drafting.composer().expect("a draft").draft;
        assert_eq!(draft.to, ["Aaron <aaron@x.test>"]);
    }

    #[test]
    fn a_server_without_contacts_leaves_those_kept() {
        let (_dir, mut app) = app();
        app.contacts_read(Some(book()));

        app.contacts_read(None);

        assert_eq!(app.contacts, book());
        assert_eq!(app.boxes.store.contacts().expect("kept"), book());
    }

    #[test]
    fn one_contact_lists_what_can_be_done() {
        let found = ways(&contact("Ada King", "ada@x.test"));

        let labels: Vec<_> = found.into_iter().map(|(label, _)| label).collect();
        assert_snapshot!(labels.join("\n"), @"
        Write to ada@x.test
        Mail from ada@x.test
        Copy +44 20 7946 0000
        Copy ada@x.test
        ");
    }
}
