//! Which messages a command acts on, named the way Himalaya's commands take them.

use serde::{Deserialize, Serialize};

use super::envelope::{FlagChange, Keyword};

/// One message: the mailbox holding it and the id the backend knows it by.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct MessageRef {
    /// The mailbox id, as `mailbox list` gives it.
    pub mailbox: String,

    /// The message id within that mailbox (an IMAP UID, a Maildir file id).
    pub id: String,
}

/// Several messages of one mailbox, for a command that takes many ids.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct Selection {
    /// The mailbox id holding every message.
    pub mailbox: String,

    /// The message ids, in the order they were picked.
    pub ids: Vec<String>,
}

/// A selection going to another mailbox, by a move or a copy.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct Transfer {
    /// The messages and the mailbox they leave.
    pub from: Selection,

    /// The mailbox id they go to.
    pub to: String,

    /// Keywords changed as they go.
    #[serde(default)]
    pub marks: Vec<Mark>,
}

/// One keyword set or cleared.
pub type Mark = (Keyword, FlagChange);

/// A keyword set or cleared on a selection.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct FlagUpdate {
    /// The messages.
    pub selection: Selection,

    /// The keyword.
    pub keyword: Keyword,

    /// Set or clear.
    pub change: FlagChange,
}

impl FlagUpdate {
    /// What takes it back.
    pub fn reversed(&self) -> Self {
        Self {
            change: self.change.opposite(),
            ..self.clone()
        }
    }
}

/// A label put on messages or taken off, a mailbox being a label where messages can be in several.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct Labeling {
    /// The label's mailbox, and the messages.
    pub selection: Selection,

    /// Put on or take off.
    pub change: FlagChange,
}

impl Labeling {
    /// What takes it back.
    pub fn reversed(&self) -> Self {
        Self {
            selection: self.selection.clone(),
            change: self.change.opposite(),
        }
    }
}

/// Every mailbox a message is in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Placed {
    /// The message's id.
    pub id: String,

    /// The mailboxes' ids.
    pub mailboxes: Vec<String>,
}

impl Placed {
    /// Whether the message is in `mailbox`.
    pub fn is_in(&self, mailbox: &str) -> bool {
        self.mailboxes.iter().any(|id| id == mailbox)
    }

    /// Puts it where `labeling` does, if that is about it.
    pub fn take_in(&mut self, labeling: &Labeling) {
        let Selection { mailbox, ids } = &labeling.selection;
        if ids.contains(&self.id) {
            self.mailboxes.retain(|id| id != mailbox);
            if labeling.change == FlagChange::Add {
                self.mailboxes.push(mailbox.clone());
            }
        }
    }
}
