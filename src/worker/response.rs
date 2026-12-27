//! What the worker answers.

use super::leftovers::Cleared;
use super::pictures::Arrived;
use super::request::{AfterDownload, BringBack};
use crate::mail::{
    Contact, Draft, EnvelopePage, HeldMail, Hold, Mailbox, MaskedAddress, MaskedState, Message,
    MessageRef, Placed, Reach, Receipt, Submit,
};

/// An answer to one request.
pub enum Response {
    /// The configured account names.
    Accounts(Vec<String>),

    /// The account's mailboxes.
    Mailboxes(Vec<Mailbox>),

    /// The mailboxes with their unread counts, where the backend has them.
    Counts(Vec<Mailbox>),

    /// Something about mail changed on the server; it answers no request.
    MailChanged,

    /// A page.
    Envelopes(EnvelopePage),

    /// A message, read.
    Message(Box<Message>),

    /// A message's raw source.
    Source(MessageRef, String),

    /// Images that came with a message, those that could be read.
    Pictures(MessageRef, Vec<Arrived>),

    /// Images a message points to, those that could be fetched.
    RemotePictures(MessageRef, Vec<Arrived>),

    /// Which mailboxes some messages are in.
    Labels(Vec<Placed>),

    /// A write on messages finished.
    Wrote(Write, Receipt),

    /// Messages were moved back, this many of them.
    BroughtBack(BringBack, usize),

    /// What an earlier run left undone was done.
    Finished,

    /// A mailbox was created, renamed or deleted; the text says which.
    MailboxesChanged(String),

    /// A draft, ready for the editor.
    Template(Box<Draft>),

    /// A draft was sent or saved.
    Submitted(Submit, Receipt),

    /// The account's address book, `None` when it has none.
    Contacts(Option<Vec<Contact>>),

    /// Whether the account has masked addresses.
    Masks(bool),

    /// The account's masked addresses.
    MaskedAddresses(Vec<MaskedAddress>),

    /// A masked address was made.
    MaskedMade(MaskedAddress),

    /// A masked address was changed.
    MaskedSet(MaskedAddress, MaskedState),

    /// What became of a draft the server was asked to hold until its time.
    Held(Hold),

    /// The messages the server holds.
    HeldMail(Vec<HeldMail>),

    /// A message was taken back from the server and is here, unless it was deleted meanwhile.
    Released(Option<MessageRef>),

    /// Attachments were written to these paths.
    Downloaded(Vec<String>, AfterDownload),

    /// What was due in the other accounts was done.
    Cleared(Cleared),

    /// The request failed.
    Failed(Failure),
}

/// A write on messages, described for the status bar.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Write {
    /// A keyword was set or cleared.
    Flag,

    /// Messages moved to `to`.
    Move {
        /// How many.
        count: usize,

        /// The destination mailbox.
        to: String,
    },

    /// Messages copied to `to`.
    Copy {
        /// How many.
        count: usize,

        /// The destination mailbox.
        to: String,
    },

    /// Messages deleted or moved to the trash.
    Delete {
        /// How many.
        count: usize,
    },
}

/// A request that failed.
pub struct Failure {
    /// What was being done, as the status bar names it.
    pub action: &'static str,

    /// The error with its whole chain of causes.
    pub error: String,

    /// How far the request got.
    pub reach: Reach,
}

impl Response {
    /// A failure of `action`, keeping every cause of `error`.
    pub fn failed(action: &'static str, error: &anyhow::Error) -> Self {
        Self::Failed(Failure {
            action,
            error: format!("{error:#}"),
            reach: Reach::of(error),
        })
    }
}
