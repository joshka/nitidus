//! The account's address book as last read, for looking people up offline and for completing
//! recipients.

use anyhow::{Context, Result};
use rusqlite::{OptionalExtension as _, Transaction, params};

use super::Store;
use crate::mail::Contact;

impl Store {
    /// The address book, empty when it was never read.
    pub fn contacts(&self) -> Result<Vec<Contact>> {
        let select = "SELECT json FROM contacts WHERE account = ?";
        let json: Option<String> = self
            .db
            .query_row(select, [&self.account], |row| row.get(0))
            .optional()
            .context("read the contacts")?;
        json.map_or_else(
            || Ok(Vec::new()),
            |json| serde_json::from_str(&json).context("decode the contacts"),
        )
    }

    /// Keeps `contacts` in place of those kept before.
    pub fn keep_contacts(&mut self, contacts: &[Contact]) -> Result<()> {
        let json = serde_json::to_string(contacts).context("encode the contacts")?;
        let write = self.db.transaction().context("keep the contacts")?;
        write
            .execute(
                "REPLACE INTO contacts VALUES (?, ?)",
                params![self.account, json],
            )
            .context("keep the contacts")?;
        replace_addresses(&write, &self.account, contacts).context("keep their addresses")?;
        write.commit().context("keep the contacts")
    }
}

/// Lists the addresses of `contacts` to complete from. One on two cards goes by the first.
fn replace_addresses(
    write: &Transaction<'_>,
    account: &str,
    contacts: &[Contact],
) -> rusqlite::Result<()> {
    write.execute("DELETE FROM contact_address WHERE account = ?", [account])?;
    let mut insert =
        write.prepare_cached("INSERT OR IGNORE INTO contact_address VALUES (?, ?, ?, ?)")?;
    for contact in contacts {
        let name = contact.name.as_deref().unwrap_or_default();
        let nicknames = contact.nicknames.iter();
        let also: Vec<&str> = nicknames
            .chain(&contact.organization)
            .map(String::as_str)
            .collect();
        for email in &contact.emails {
            insert.execute(params![account, email.to_lowercase(), name, also.join(" ")])?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;
    use crate::mail::Address;
    use crate::store::Met;

    /// Grace, who goes by Amazing at the Navy.
    fn grace() -> Contact {
        Contact {
            name: Some("Grace Hopper".to_owned()),
            nicknames: vec!["Amazing".to_owned()],
            organization: Some("US Navy".to_owned()),
            emails: vec!["Grace@navy.test".to_owned()],
            phones: Vec::new(),
        }
    }

    /// The mail address `email` of someone calling themselves `name`.
    fn person(name: &str, email: &str) -> Address {
        Address {
            name: Some(name.to_owned()),
            email: email.to_owned(),
        }
    }

    #[test]
    fn the_address_book_is_replaced_as_a_whole() {
        let mut store = Store::in_memory("demo").expect("a store");
        let old = Contact {
            emails: vec!["old@x.test".to_owned()],
            ..Contact::default()
        };
        store.keep_contacts(&[old]).expect("kept");

        store.keep_contacts(&[grace()]).expect("kept");

        assert_eq!(store.contacts().expect("contacts"), [grace()]);
        assert_eq!(store.people("old").expect("people"), []);
    }

    #[rstest]
    #[case::name("hop")]
    #[case::nickname("amaz")]
    #[case::organization("navy")]
    #[case::address("grace@")]
    fn someone_never_written_to_is_completed_by(#[case] typed: &str) {
        let mut store = Store::in_memory("demo").expect("a store");
        store.keep_contacts(&[grace()]).expect("kept");

        let found = store.people(typed).expect("people");

        assert_eq!(found, [person("Grace Hopper", "grace@navy.test")]);
    }

    #[test]
    fn contacts_come_after_those_written_to_and_before_those_only_heard_from() {
        let mut store = Store::in_memory("demo").expect("a store");
        let written = person("Greg", "greg@x.test");
        let heard = person("Grant", "grant@x.test");
        store.meet([&heard, &heard], Met::Heard).expect("met");
        store.meet([&written], Met::Written).expect("met");
        store.keep_contacts(&[grace()]).expect("kept");

        let found = store.people("gr").expect("people");

        let emails: Vec<_> = found.iter().map(|person| person.email.as_str()).collect();
        assert_eq!(emails, ["greg@x.test", "grace@navy.test", "grant@x.test"]);
    }

    #[test]
    fn the_name_in_the_address_book_wins_over_the_one_in_their_mail() {
        let mut store = Store::in_memory("demo").expect("a store");
        store
            .meet([&person("ghopper", "grace@navy.test")], Met::Written)
            .expect("met");
        store.keep_contacts(&[grace()]).expect("kept");

        let found = store.people("ghop").expect("people");

        assert_eq!(found, [person("Grace Hopper", "grace@navy.test")]);
    }
}
