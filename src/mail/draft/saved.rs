//! A saved draft, read back to be edited.

use std::path::PathBuf;

use super::file::split_addresses;
use super::{Template, Thread};
use crate::mail::Message;
use crate::mail::envelope::Address;

/// The width the text of a draft written elsewhere as HTML is laid out at.
const HTML_WIDTH: usize = 72;

impl Template {
    /// The template a saved draft makes: the message decoded, its attachments written to `files`,
    /// and its `Bcc:` from the raw source, as reading a message leaves that out.
    pub fn from_saved(message: &Message, raw: &[u8], files: Vec<PathBuf>) -> Self {
        let headers = &message.headers;
        Self {
            from: headers.from.first().cloned(),
            to: headers.to.clone(),
            cc: headers.cc.clone(),
            bcc: blind_copies(raw),
            subject: headers.subject.clone(),
            body: message.body(HTML_WIDTH),
            files,
            thread: Thread::saved(headers),
            ..Self::default()
        }
    }
}

/// The addresses of the `Bcc:` header, each kept as written.
fn blind_copies(raw: &[u8]) -> Vec<Address> {
    let text = String::from_utf8_lossy(raw).replace("\r\n", "\n");
    let head = text.split("\n\n").next().unwrap_or_default();
    let unfolded = head.replace("\n ", " ").replace("\n\t", " ");
    let list = unfolded
        .lines()
        .filter_map(|line| line.split_once(':'))
        .find(|(key, _)| key.eq_ignore_ascii_case("bcc"))
        .map(|(_, value)| split_addresses(value));
    let bare = |email| Address { name: None, email };
    list.unwrap_or_default().into_iter().map(bare).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blind_copies_are_read_from_a_folded_header_only() {
        let raw = b"To: ada@x.test\r\nBCC: rae@x.test,\r\n \"Hopper, Grace\" <g@x.test>\r\n\r\nBcc: no\r\n";

        let emails: Vec<String> = blind_copies(raw).into_iter().map(|a| a.email).collect();

        assert_eq!(emails, ["rae@x.test", "\"Hopper, Grace\" <g@x.test>"]);
    }
}
