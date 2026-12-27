//! The mail side: Himalaya's own commands, run in-process over one session.
//!
//! nitidus couples to Himalaya's versioned `--json` output rather than its Rust types, which only
//! [`accounts`] uses for more than the odd value: each operation builds an argv, Himalaya's clap
//! grammar parses it, and the printed JSON is decoded into the small types of this module. See
//! `docs/conventions/mail.md`.

mod accounts;
mod client;
mod contact;
mod draft;
mod envelope;
mod html;
mod image;
mod invitation;
mod mailbox;
mod message;
mod outage;
mod percent;
mod receipt;
mod selection;
mod suggestion;

#[cfg(test)]
pub mod fixtures;
#[cfg(test)]
mod jmap_server;
#[cfg(test)]
mod jmap_tests;
#[cfg(test)]
mod pimdir_tests;
#[cfg(test)]
mod tests;

pub use accounts::{Accounts, OwnAccounts};
pub use client::{Change, HeldMail, Hold, MailClient, MaskedAddress, MaskedState};
pub use contact::Contact;
pub use draft::{ComposeKind, Draft, ReplyScope, Submit, Template, split_addresses};
pub use envelope::{
    Address, Envelope, EnvelopePage, FlagChange, HIDDEN, Keyword, PageQuery, RETURNED, email_of,
};
pub use html::{Look, Run, Showing, lines as html_lines};
pub use image::{Image, Source};
pub use invitation::{Answer, Invitation, Purpose, Rsvp, When, event_text, when_placed};
pub use mailbox::{Mailbox, Role};
pub use message::{Headers, Message};
pub use outage::Reach;
pub use percent::decoded as percent_decoded;
pub use receipt::{DeleteAction, Receipt};
pub use selection::{FlagUpdate, Labeling, Mark, MessageRef, Placed, Selection, Transfer};
pub use suggestion::{Suggestion, suggestions};
