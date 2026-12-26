//! Naming a message in a list drawn from several mailboxes. Backends number messages within a
//! mailbox, so there a row's id is the mailbox's and the message's together.

/// Between the two. No backend's id holds a unit separator.
const SEPARATOR: char = '\u{1f}';

/// The row id of the message `id` of `mailbox`.
pub fn row_id(mailbox: &str, id: &str) -> String {
    format!("{mailbox}{SEPARATOR}{id}")
}

/// The mailbox and message a row id names, `None` for a plain message id.
pub fn row_parts(row: &str) -> Option<(&str, &str)> {
    row.split_once(SEPARATOR)
}
