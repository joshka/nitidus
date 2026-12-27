//! Calling JMAP methods no Himalaya command covers, through `jmap request`.

use anyhow::{Context as _, Result, bail};
use himalaya::unified::backend::Backend;
use io_jmap::rfc8620::session::JmapSession;
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use super::MailClient;

/// The capability every request uses.
const CORE: &str = "urn:ietf:params:jmap:core";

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

/// The objects a `get` found.
#[derive(Deserialize)]
pub struct Found<T> {
    /// The objects.
    pub list: Vec<T>,
}

/// What the method calls of one request were answered.
pub struct Said(Vec<(String, Value, String)>);

impl Said {
    /// Takes the first answer left to the call named `call`.
    pub fn take<T: DeserializeOwned>(&mut self, call: &str) -> Result<T> {
        let answers = &mut self.0;
        let index = answers.iter().position(|(.., of)| of == call);
        let (method, said, _) = answers.remove(index.context("the server left out an answer")?);
        if method == "error" {
            bail!("the server refused: {}", reason(&said));
        }
        serde_json::from_value(said).with_context(|| format!("read the answer to {method}"))
    }
}

impl MailClient {
    /// The session with the JMAP server, `None` when the account's mail is kept elsewhere.
    pub(super) fn jmap_session(&mut self) -> Result<Option<&JmapSession>> {
        if !matches!(self.storage(), Ok(Some(Backend::Jmap))) {
            return Ok(None);
        }
        if self.session.jmap.is_none() {
            self.open_jmap()?;
        }
        let (_, client) = self.session.jmap.as_ref().context("no JMAP session")?;
        client.session().context("no JMAP session").map(Some)
    }

    /// The account to ask for what `capability` covers, `None` when the server offers none.
    pub(super) fn jmap_account(&mut self, capability: &str) -> Result<Option<String>> {
        let session = self.jmap_session()?;
        let account = session.and_then(|session| session.account_for(capability).ok());
        Ok(account.map(str::to_owned))
    }

    /// Makes method calls that need `capabilities` and answers what each said.
    pub(super) fn call(&mut self, capabilities: &[&str], calls: &Value) -> Result<Said> {
        let using: Vec<&str> = [CORE].iter().chain(capabilities).copied().collect();
        let request = json!({"using": using, "methodCalls": calls}).to_string();
        let answer: Answer = self.run(["jmap", "request", "--", &request])?.decode()?;
        Ok(Said(answer.response.method_responses))
    }
}

/// Why the server refused something.
pub fn reason(error: &Value) -> &str {
    let said = error["description"].as_str().or(error["type"].as_str());
    said.unwrap_or("no reason given")
}

/// A reference to what an earlier call of the same request answers at `path`.
pub fn back_to(call: &str, method: &str, path: &str) -> Value {
    json!({"resultOf": call, "name": method, "path": path})
}
