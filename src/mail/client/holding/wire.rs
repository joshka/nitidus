//! What JMAP servers answer about submissions, as far as holding mail needs it.

use anyhow::{Context as _, Result, bail};
use jiff::Timestamp;
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

/// The raw answer of `jmap request`.
#[derive(Deserialize)]
pub struct Answer {
    /// What the server said.
    pub response: Answers,
}

/// The answers to the method calls of one request.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Answers {
    /// Each as its method's name, what it says and the call's name.
    pub method_responses: Vec<(String, Value, String)>,
}

/// The objects a `get` found.
#[derive(Deserialize)]
pub struct Found<T> {
    /// The objects.
    pub list: Vec<T>,
}

/// An address as JMAP gives it.
#[derive(Deserialize)]
pub struct Mailed {
    /// The address alone.
    pub email: String,
}

/// Who a message is from and goes to, as the server read it.
#[derive(Deserialize)]
pub struct Envelope {
    /// The senders.
    pub from: Option<Vec<Mailed>>,

    /// The recipients.
    pub to: Option<Vec<Mailed>>,

    /// The carbon-copy recipients.
    pub cc: Option<Vec<Mailed>>,

    /// The blind carbon-copy recipients.
    pub bcc: Option<Vec<Mailed>>,
}

/// A sender the account may use.
#[derive(Deserialize)]
pub struct Identity {
    /// Its id.
    pub id: String,

    /// Its address.
    pub email: String,
}

/// A submission as the server keeps it.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Submission {
    /// Its id.
    pub id: String,

    /// The message it sends.
    pub email_id: String,

    /// When it does.
    pub send_at: Timestamp,

    /// Whether it can still be taken back: `pending`, `final` or `canceled`.
    pub undo_status: String,
}

/// What a message is about.
#[derive(Deserialize)]
pub struct Subject {
    /// The message's id.
    pub id: String,

    /// Its subject.
    pub subject: Option<String>,
}

/// What the method calls of one request were answered.
pub struct Said(pub Vec<(String, Value, String)>);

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

/// Why the server refused something.
pub fn reason(error: &Value) -> &str {
    let said = error["description"].as_str().or(error["type"].as_str());
    said.unwrap_or("no reason given")
}

/// A reference to what an earlier call of the same request answers at `path`.
pub fn back_to(call: &str, method: &str, path: &str) -> Value {
    json!({"resultOf": call, "name": method, "path": path})
}
