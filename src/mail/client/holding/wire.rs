//! What JMAP servers answer about submissions, as far as holding mail needs it.

use jiff::Timestamp;
use serde::Deserialize;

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
