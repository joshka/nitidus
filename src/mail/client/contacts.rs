//! The account's address book, over JMAP (RFC 9610). No Himalaya command reads contacts.

use anyhow::Result;
use serde::Deserialize;
use serde_json::{Value, json};

use super::MailClient;
use super::jmap::{Found, back_to};
use crate::mail::contact::{Card, Contact};

/// The capability of servers that have address books.
const CONTACTS: &str = "urn:ietf:params:jmap:contacts";

/// How many cards are asked for at once. RFC 8620 has servers allow at least 500.
const PAGE: usize = 500;

/// The parts of a card that are used.
const PARTS: [&str; 5] = ["name", "nicknames", "organizations", "emails", "phones"];

/// Which cards there are.
#[derive(Deserialize)]
struct Listed {
    /// The ids on this page.
    ids: Vec<String>,

    /// How many there are on every page.
    #[serde(default)]
    total: usize,
}

impl MailClient {
    /// Everyone in the address book, by name, or `None` when the account has none that can be read.
    pub fn contacts(&mut self) -> Result<Option<Vec<Contact>>> {
        let Some(account) = self.jmap_account(CONTACTS)? else {
            return Ok(None);
        };
        let (mut contacts, mut seen) = (Vec::new(), 0);
        loop {
            let (listed, cards) = self.cards(&account, seen)?;
            seen += listed.ids.len();
            contacts.extend(cards.into_iter().filter_map(Card::contact));
            if listed.ids.is_empty() || seen >= listed.total {
                break;
            }
        }
        contacts.sort_by_cached_key(|contact| contact.title().to_lowercase());
        Ok(Some(contacts))
    }

    /// The cards of one page, from the one at `position`.
    fn cards(&mut self, account: &str, position: usize) -> Result<(Listed, Vec<Card>)> {
        let query = json!({
            "accountId": account, "position": position, "limit": PAGE, "calculateTotal": true,
        });
        let get = json!({
            "accountId": account, "#ids": back_to("q", "ContactCard/query", "/ids"),
            "properties": PARTS,
        });
        let calls: Value = json!([
            ["ContactCard/query", query, "q"],
            ["ContactCard/get", get, "c"]
        ]);
        let mut answers = self.call(&[CONTACTS], &calls)?;
        let listed = answers.take("q")?;
        let found: Found<Card> = answers.take("c")?;
        Ok((listed, found.list))
    }
}

#[cfg(test)]
mod tests {
    use tempfile::TempDir;

    use super::*;
    use crate::demo::{self, Store};
    use crate::mail::jmap_server::{JmapServer, Keeps};

    /// A server with three cards that gives out two at a time.
    fn paging(method: &str, arguments: &Value) -> Value {
        match method {
            "ContactCard/query" if arguments["position"] == 0 => {
                json!({"ids": ["1", "2"], "total": 3})
            }
            "ContactCard/query" => json!({"ids": ["3"], "total": 3}),
            _ => json!({"list": [{"id": "1", "name": {"full": "Zed"}}, {"id": "2"}]}),
        }
    }

    /// A server that lets nobody read contacts.
    fn refusing(_method: &str, _arguments: &Value) -> Value {
        json!({"type": "forbidden"})
    }

    #[test]
    fn every_page_of_the_address_book_is_read() {
        let server = JmapServer::start(Keeps::Open, paging);

        let contacts = server.client().contacts().expect("read").expect("a book");

        let titles: Vec<_> = contacts.iter().map(Contact::title).collect();
        assert_eq!(titles, ["Zed", "Zed"]);
        assert_eq!(server.called("ContactCard/get"), 2);
    }

    #[test]
    fn an_answer_that_makes_no_sense_is_a_failure_not_an_empty_book() {
        let server = JmapServer::start(Keeps::Open, refusing);

        assert!(server.client().contacts().is_err());
    }

    #[test]
    fn an_account_kept_in_files_has_no_address_book() {
        let dir = TempDir::new().expect("a temporary directory");
        let config = demo::create(dir.path(), Store::Maildir).expect("the demo");

        let contacts = MailClient::new(vec![config], None).contacts();

        assert_eq!(contacts.expect("an answer"), None);
    }
}
