//! The people in an account's address book, as JMAP gives them (RFC 9610, with the `JSContact`
//! cards of RFC 9553).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::envelope::Address;
use super::invitation::one_line;

/// Where an entry without a preference sorts: after the last RFC 9553 allows, which is 100.
const NO_PREFERENCE: u32 = 101;

/// Someone in the address book, or a company.
#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
pub struct Contact {
    /// Their name, `None` for a card that only has an organization or an address.
    pub name: Option<String>,

    /// What else they are called.
    pub nicknames: Vec<String>,

    /// Where they work.
    pub organization: Option<String>,

    /// Their mail addresses, the preferred one first.
    pub emails: Vec<String>,

    /// Their phone numbers, the preferred one first.
    pub phones: Vec<String>,
}

impl Contact {
    /// What to call them: their name, else their organization, else an address or number.
    pub fn title(&self) -> &str {
        let organization = self.organization.as_ref();
        let known = self.name.as_ref().or(organization);
        let known = known.or(self.emails.first()).or(self.phones.first());
        known.map_or("(no name)", String::as_str)
    }

    /// Their addresses, each with their name.
    pub fn addresses(&self) -> impl Iterator<Item = Address> {
        self.emails.iter().map(|email| Address {
            name: self.name.clone(),
            email: email.clone(),
        })
    }

    /// Whether `email` is one of their addresses.
    pub fn has_address(&self, email: &str) -> bool {
        self.emails
            .iter()
            .any(|own| own.eq_ignore_ascii_case(email))
    }
}

/// A contact card as the server sends it, as far as it is used.
#[derive(Deserialize)]
#[serde(default)]
#[derive(Default)]
pub struct Card {
    /// The name.
    name: Option<CardName>,

    /// Nicknames by id.
    nicknames: Option<BTreeMap<String, Named>>,

    /// Organizations by id.
    organizations: Option<BTreeMap<String, Named>>,

    /// Mail addresses by id.
    emails: Option<BTreeMap<String, Reachable>>,

    /// Phone numbers by id.
    phones: Option<BTreeMap<String, Reachable>>,
}

/// A name, whole or in parts; servers may leave out either.
#[derive(Deserialize)]
struct CardName {
    /// The whole.
    full: Option<String>,

    /// The parts, in the order they are written.
    #[serde(default)]
    components: Vec<NamePart>,
}

/// One part of a name.
#[derive(Deserialize)]
struct NamePart {
    /// What it is, such as `given` or `surname`.
    #[serde(default)]
    kind: String,

    /// Its text.
    #[serde(default)]
    value: String,
}

/// Something with a name.
#[derive(Deserialize)]
struct Named {
    /// The name.
    name: Option<String>,
}

/// A way to reach someone.
#[derive(Deserialize)]
struct Reachable {
    /// The mail address or phone number.
    #[serde(alias = "address", alias = "number")]
    at: String,

    /// How much it is preferred, 1 the most.
    pref: Option<u32>,
}

impl Card {
    /// The contact on it, `None` when it holds nothing to find or reach them by.
    pub fn contact(self) -> Option<Contact> {
        let contact = Contact {
            name: self.name.and_then(CardName::written),
            nicknames: names(self.nicknames),
            organization: names(self.organizations).into_iter().next(),
            emails: reachable(self.emails, |at| sendable(&at).then_some(at)),
            phones: reachable(self.phones, |at| one_line(&at)),
        };
        (contact != Contact::default()).then_some(contact)
    }
}

impl CardName {
    /// The name on one line.
    fn written(self) -> Option<String> {
        let full = self.full.as_deref().and_then(one_line);
        full.or_else(|| {
            let parts = self.components.iter();
            let parts = parts.filter(|part| part.kind != "separator");
            let parts: Vec<&str> = parts.map(|part| part.value.as_str()).collect();
            one_line(&parts.join(" "))
        })
    }
}

/// The names in `named` that aren't blank, on one line each.
fn names(named: Option<BTreeMap<String, Named>>) -> Vec<String> {
    let named = named.into_iter().flatten();
    named
        .filter_map(|(_, named)| one_line(&named.name?))
        .collect()
}

/// The ways to reach someone that `clean` accepts, the preferred first.
fn reachable(
    ways: Option<BTreeMap<String, Reachable>>,
    clean: impl Fn(String) -> Option<String>,
) -> Vec<String> {
    let mut ways: Vec<Reachable> = ways.into_iter().flatten().map(|(_, way)| way).collect();
    ways.sort_by_key(|way| way.pref.unwrap_or(NO_PREFERENCE));
    ways.into_iter().filter_map(|way| clean(way.at)).collect()
}

/// Whether `address` can stand in a header without ending it or adding a second recipient.
fn sendable(address: &str) -> bool {
    let breaks = |c: char| c.is_whitespace() || c.is_control() || "<>,;\"()".contains(c);
    address.contains('@') && !address.contains(breaks)
}

#[cfg(test)]
mod tests {
    use rstest::rstest;
    use serde_json::{Value, json};

    use super::*;

    /// The contact on the card `json`.
    fn contact(json: Value) -> Option<Contact> {
        let card: Card = serde_json::from_value(json).expect("a card");
        card.contact()
    }

    #[test]
    fn a_card_gives_names_and_ways_to_reach_them_preferred_first() {
        let contact = contact(json!({
            "id": "1", "@type": "Card", "uid": "x",
            "name": {"full": "Ada Lovelace"},
            "nicknames": {"k": {"name": "Countess"}},
            "organizations": {"o": {"name": "Analytical Engines"}},
            "emails": {
                "a": {"address": "ada@home.test"},
                "b": {"address": "ada@work.test", "pref": 1},
            },
            "phones": {"p": {"number": "+44 20 7946 0000", "features": {"voice": true}}},
        }));

        let expected = Contact {
            name: Some("Ada Lovelace".to_owned()),
            nicknames: vec!["Countess".to_owned()],
            organization: Some("Analytical Engines".to_owned()),
            emails: vec!["ada@work.test".to_owned(), "ada@home.test".to_owned()],
            phones: vec!["+44 20 7946 0000".to_owned()],
        };
        assert_eq!(contact, Some(expected));
    }

    #[rstest]
    #[case::in_parts(
        json!({"name": {"components": [
            {"kind": "given", "value": "Grace"}, {"kind": "separator", "value": " "},
            {"kind": "surname", "value": "Hopper"},
        ]}}),
        "Grace Hopper"
    )]
    #[case::over_two_lines(json!({"name": {"full": "Grace\nBcc: x"}}), "Grace Bcc: x")]
    #[case::a_company(json!({"organizations": {"o": {"name": "Parcel Post"}}}), "Parcel Post")]
    #[case::an_address_alone(json!({"emails": {"a": {"address": "a@x.test"}}}), "a@x.test")]
    fn a_card_is_called_by_the_best_name_on_it(#[case] card: Value, #[case] title: &str) {
        assert_eq!(contact(card).expect("a contact").title(), title);
    }

    #[rstest]
    #[case::empty(json!({"name": null}))]
    #[case::an_address_that_would_add_a_header(
        json!({"emails": {"a": {"address": "a@x.test\r\nBcc: b@x.test"}}})
    )]
    #[case::two_addresses_in_one(json!({"emails": {"a": {"address": "a@x.test,b@x.test"}}}))]
    fn a_card_with_nothing_to_use_is_left_out(#[case] card: Value) {
        assert_eq!(contact(card), None);
    }
}
