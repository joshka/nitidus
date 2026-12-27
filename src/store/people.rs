//! The people the account has written to or heard from, for completing recipients.

use anyhow::{Context, Result};
use rusqlite::params;

use super::Store;
use crate::mail::Address;

/// How many matches a completion offers.
const OFFERED: i64 = 8;

/// Address parts that name a program rather than someone to write to.
const UNATTENDED: [&str; 5] = [
    "noreply",
    "no-reply",
    "donotreply",
    "notifications@",
    "mailer-daemon",
];

/// How an address was come by.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Met {
    /// They wrote to the account.
    Heard,

    /// The account wrote to them, which counts for more.
    Written,
}

impl Store {
    /// Remembers `people`, skipping addresses nobody reads.
    pub fn meet<'a>(
        &mut self,
        people: impl IntoIterator<Item = &'a Address>,
        how: Met,
    ) -> Result<()> {
        let written = i64::from(how == Met::Written);
        let upsert = "INSERT INTO person VALUES (?, ?, ?, ?, 1)
            ON CONFLICT (account, email) DO UPDATE SET
                name = CASE excluded.name WHEN '' THEN name ELSE excluded.name END,
                written = written + excluded.written,
                seen = seen + 1";
        let write = self.db.transaction().context("remember people")?;
        for person in people {
            let email = person.email.to_lowercase();
            if UNATTENDED.iter().any(|part| email.contains(part)) {
                continue;
            }
            let name = person.name.as_deref().unwrap_or_default();
            write
                .prepare_cached(upsert)?
                .execute(params![self.account, email, name, written])?;
        }
        write.commit().context("remember people")
    }

    /// People whose name or address has a word starting with `typed`: those written to most, then
    /// the rest of the address book, then those only heard from. The address book also finds them
    /// by nickname and organization, and its name for them is the one used.
    pub fn people(&self, typed: &str) -> Result<Vec<Address>> {
        let typed = typed.replace(['%', '_', '\\'], "");
        let select = "WITH met AS (SELECT * FROM person WHERE account = ?1),
                book AS (SELECT * FROM contact_address WHERE account = ?1)
            SELECT coalesce(nullif(book.name, ''), met.name, ''),
                coalesce(book.email, met.email) AS address
            FROM met FULL JOIN book ON book.email = met.email
            WHERE address LIKE ?2 || '%'
              OR concat_ws(' ', '', book.name, book.also, met.name) LIKE '% ' || ?2 || '%'
            ORDER BY coalesce(met.written, 0) DESC, book.email IS NULL,
                coalesce(met.seen, 0) DESC, address
            LIMIT ?3";
        let mut statement = self.db.prepare_cached(select).context("find people")?;
        let rows = statement
            .query_map(params![self.account, typed, OFFERED], |row| {
                let name: String = row.get(0)?;
                Ok(Address {
                    name: (!name.is_empty()).then_some(name),
                    email: row.get(1)?,
                })
            })
            .context("find people")?;
        rows.collect::<rusqlite::Result<_>>().context("find people")
    }
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    /// Someone named `name` at `email`.
    fn person(name: &str, email: &str) -> Address {
        Address {
            name: Some(name.to_owned()).filter(|name| !name.is_empty()),
            email: email.to_owned(),
        }
    }

    #[rstest]
    #[case::first_name("gr", &["grace@x.test", "greg@x.test"])]
    #[case::last_name("hop", &["grace@x.test"])]
    #[case::address("greg@", &["greg@x.test"])]
    #[case::a_wildcard_is_only_text("%", &["grace@x.test", "greg@x.test"])]
    #[case::nobody("zed", &[])]
    fn people_are_offered_by_name_or_address(#[case] typed: &str, #[case] expected: &[&str]) {
        let mut store = Store::in_memory("demo").expect("a store");
        let greg = person("Greg", "greg@x.test");
        let grace = person("Grace Hopper", "Grace@x.test");
        let bot = person("Great Bot", "noreply@x.test");
        store
            .meet([&greg, &greg, &grace, &bot], Met::Heard)
            .expect("met");
        store.meet([&grace], Met::Written).expect("met");

        let found = store.people(typed).expect("people");

        let emails: Vec<&str> = found.iter().map(|person| person.email.as_str()).collect();
        assert_eq!(emails, expected);
    }
}
