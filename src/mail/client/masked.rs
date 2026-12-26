//! Masked addresses: made up by the server, one for each site or list, so any of them can be shut
//! off alone. This is Fastmail's extension to JMAP (<https://www.fastmail.com/dev/>), which no
//! Himalaya command covers, so it goes through `jmap request`.

use anyhow::{Context as _, Result, bail};
use himalaya::unified::backend::Backend;
use jiff::Timestamp;
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use super::MailClient;

/// The capability of servers that have masked addresses.
const MASKED: &str = "https://www.fastmail.com/dev/maskedemail";

/// One masked address.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct MaskedAddress {
    /// Its id.
    pub id: String,

    /// The address.
    pub email: String,

    /// What happens to mail sent to it.
    pub state: MaskedState,

    /// What the user says it is for.
    #[serde(default)]
    pub description: String,

    /// The site it was made for, set by password managers.
    #[serde(default)]
    pub for_domain: String,

    /// When it last got mail.
    #[serde(default)]
    pub last_message_at: Option<Timestamp>,
}

/// What happens to mail sent to a masked address.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum MaskedState {
    /// It arrives, and the address becomes enabled; without any mail the server forgets it.
    Pending,

    /// It arrives.
    Enabled,

    /// It goes straight to the trash.
    Disabled,

    /// It bounces.
    Deleted,
}

/// The raw answer of `jmap request`.
#[derive(Deserialize)]
struct Answer {
    /// What the server said.
    response: Answers,
}

/// The answers to the method calls of one request.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Answers {
    /// Each as its method's name, what it says and the call's name.
    method_responses: Vec<(String, Value, String)>,
}

/// What `MaskedEmail/get` found.
#[derive(Deserialize)]
struct Found {
    /// The addresses.
    list: Vec<MaskedAddress>,
}

/// What the server fills in of a new address.
#[derive(Deserialize)]
struct Made {
    /// Its id.
    id: String,

    /// The address.
    email: String,
}

impl MailClient {
    /// Whether the account has masked addresses.
    pub fn has_masked_addresses(&mut self) -> Result<bool> {
        Ok(self.masking_account()?.is_some())
    }

    /// The account's masked addresses still in use, those that got mail last first.
    pub fn masked_addresses(&mut self) -> Result<Vec<MaskedAddress>> {
        let found: Found = self.ask_masked("get", json!({"ids": null}))?;
        let mut addresses = found.list;
        addresses.retain(|address| address.state != MaskedState::Deleted);
        addresses.sort_by_key(|address| std::cmp::Reverse(address.last_message_at));
        Ok(addresses)
    }

    /// Makes an address for what `description` says. It is enabled from the start: a pending one is
    /// forgotten after a day without mail, however widely it was given out.
    pub fn make_masked_address(&mut self, description: &str) -> Result<MaskedAddress> {
        let new = json!({"state": "enabled", "description": description});
        let set: Value = self.ask_masked("set", json!({"create": {"new": new}}))?;
        let made = set["created"].get("new").cloned();
        let Some(made) = made else {
            bail!("{}", reason(&set["notCreated"]["new"]));
        };
        let made: Made = serde_json::from_value(made).context("read the new address")?;
        Ok(MaskedAddress {
            id: made.id,
            email: made.email,
            state: MaskedState::Enabled,
            description: description.to_owned(),
            for_domain: String::new(),
            last_message_at: None,
        })
    }

    /// Has mail to `address` arrive again, or go to the trash.
    pub fn set_masked_state(&mut self, address: &MaskedAddress, state: MaskedState) -> Result<()> {
        let state = match state {
            MaskedState::Enabled | MaskedState::Pending => "enabled",
            MaskedState::Disabled => "disabled",
            MaskedState::Deleted => "deleted",
        };
        let update = json!({"update": {&address.id: {"state": state}}});
        let set: Value = self.ask_masked("set", update)?;
        if set["updated"].get(&address.id).is_none() {
            bail!("{}", reason(&set["notUpdated"][&address.id]));
        }
        Ok(())
    }

    /// The account to ask for masked addresses, `None` when there is none.
    fn masking_account(&mut self) -> Result<Option<String>> {
        if !matches!(self.storage(), Ok(Some(Backend::Jmap))) {
            return Ok(None);
        }
        if self.session.jmap.is_none() {
            self.open_jmap()?;
        }
        let (_, client) = self.session.jmap.as_ref().context("no JMAP session")?;
        let session = client.session().context("no JMAP session")?;
        Ok(session.account_for(MASKED).ok().map(str::to_owned))
    }

    /// Calls a method on masked addresses and answers what it said.
    fn ask_masked<T: DeserializeOwned>(&mut self, method: &str, mut arguments: Value) -> Result<T> {
        let account = self.masking_account()?;
        arguments["accountId"] = account
            .context("this account has no masked addresses")?
            .into();
        let request = json!({
            "using": ["urn:ietf:params:jmap:core", MASKED],
            "methodCalls": [[format!("MaskedEmail/{method}"), arguments, "0"]],
        });
        let request = request.to_string();
        let answer: Answer = self.run(["jmap", "request", "--", &request])?.decode()?;
        let mut answers = answer.response.method_responses.into_iter();
        let (method, said, _) = answers.next().context("the server gave no answer")?;
        if method == "error" {
            bail!("{}", reason(&said));
        }
        serde_json::from_value(said).with_context(|| format!("read the answer to {method}"))
    }
}

/// Why the server refused something.
fn reason(error: &Value) -> String {
    if error["type"] == "rateLimit" {
        return "the server allows no more new addresses for now".to_owned();
    }
    let said = error["description"].as_str().or(error["type"].as_str());
    format!("the server refused: {}", said.unwrap_or("no reason given"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mail::jmap_server::{JmapServer, Keeps};

    /// A server with three masked addresses, that makes more.
    fn masking(method: &str, arguments: &Value) -> Value {
        match method {
            "MaskedEmail/get" => json!({"list": [
                address("old", "enabled", Some("2026-01-01T00:00:00Z")),
                address("gone", "deleted", None),
                address("new", "disabled", Some("2026-06-01T00:00:00Z")),
            ]}),
            "MaskedEmail/set" => json!({
                "created": {"new": {"id": "3", "email": arguments["create"]["new"]["state"]}},
                "updated": arguments["update"],
            }),
            _ => json!({}),
        }
    }

    /// A server that refuses every change.
    fn refusing(_method: &str, _arguments: &Value) -> Value {
        json!({
            "notCreated": {"new": {"type": "rateLimit"}},
            "notUpdated": {"1": {"type": "forbidden"}},
        })
    }

    /// An address as the server lists it.
    fn address(name: &str, state: &str, last: Option<&str>) -> Value {
        json!({
            "id": name, "email": format!("{name}@mask.test"), "state": state, "description": "",
            "forDomain": "https://shop.test", "lastMessageAt": last, "createdBy": "x", "url": null,
        })
    }

    #[test]
    fn those_in_use_are_listed_by_their_last_mail() {
        let server = JmapServer::start(Keeps::Open, masking);

        let listed = server.client().masked_addresses().expect("a list");

        let ids: Vec<_> = listed.iter().map(|address| address.id.as_str()).collect();
        assert_eq!(ids, ["new", "old"]);
    }

    #[test]
    fn a_new_address_is_enabled_so_the_server_keeps_it() {
        let server = JmapServer::start(Keeps::Open, masking);

        let made = server.client().make_masked_address("Shop").expect("made");

        assert_eq!(
            (made.email.as_str(), made.description.as_str()),
            ("enabled", "Shop")
        );
    }

    #[test]
    fn a_refusal_says_why() {
        let server = JmapServer::start(Keeps::Open, refusing);
        let mut client = server.client();

        let limited = client.make_masked_address("").expect_err("a refusal");
        let mut own: MaskedAddress =
            serde_json::from_value(address("1", "enabled", None)).expect("an address");
        own.state = MaskedState::Enabled;
        let kept = client.set_masked_state(&own, MaskedState::Disabled);

        assert!(limited.to_string().contains("no more new addresses"));
        assert!(
            kept.expect_err("a refusal")
                .to_string()
                .contains("forbidden")
        );
    }
}
