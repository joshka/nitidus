//! The demo's address book. Mail kept in files has none, so it is put where nitidus keeps the one
//! a JMAP server gave it.

use std::path::Path;

use anyhow::Result;

use crate::mail::Contact;
use crate::store::Store;

/// Each contact's name, nickname, organization, address and phone number, empty where unknown.
const CONTACTS: [[&str; 5]; 6] = [
    [
        "Ada Lovelace",
        "Countess",
        "Analytical Engines",
        "ada@analytical.test",
        "+44 20 7946 0018",
    ],
    ["Alan Turing", "", "Hut 8", "alan@hut8.test", ""],
    [
        "Barbara Liskov",
        "",
        "CLU",
        "barbara@clu.test",
        "+1 617 555 0139",
    ],
    [
        "Grace Hopper",
        "Amazing Grace",
        "US Navy",
        "grace@cobol.test",
        "+1 212 555 0106",
    ],
    [
        "Katherine Johnson",
        "",
        "Langley",
        "katherine@langley.test",
        "+1 757 555 0162",
    ],
    ["", "", "Parcel Post", "help@parcel.test", "+1 800 555 0100"],
];

/// Puts the contacts of the demo account in the store at `database`.
pub fn seed(database: &Path) -> Result<()> {
    let contacts = CONTACTS.map(contact);
    Store::open(database, "demo")?.keep_contacts(&contacts)
}

/// One row of the table as a contact.
fn contact([name, nickname, organization, email, phone]: [&str; 5]) -> Contact {
    let known = |text: &str| (!text.is_empty()).then(|| text.to_owned());
    Contact {
        name: known(name),
        nicknames: known(nickname).into_iter().collect(),
        organization: known(organization),
        emails: vec![email.to_owned()],
        phones: known(phone).into_iter().collect(),
    }
}
