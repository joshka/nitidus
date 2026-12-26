//! Which conversation a draft belongs to.
//!
//! Himalaya threads a reply by reading the message it answers, by its id, when the reply is sent.
//! By then that message may have been archived, and a reply saved to Drafts has lost the link
//! altogether. So a draft remembers the `Message-ID`s itself.

use std::fmt::Write as _;

use serde::{Deserialize, Serialize};

use crate::mail::Headers;

/// The `Message-ID`s that place a draft in a conversation, without angle brackets.
#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
pub struct Thread {
    /// The message answered, `None` in a forward.
    in_reply_to: Option<String>,

    /// The conversation so far, oldest first, ending with the message answered or forwarded.
    references: Vec<String>,
}

impl Thread {
    /// The thread of a reply to the message with `source` as its headers, `None` when that has no
    /// `Message-ID` to refer to.
    pub fn answering(source: &Headers) -> Option<Self> {
        let forwarding = Self::forwarding(source)?;
        Some(Self {
            in_reply_to: source.message_id.clone(),
            ..forwarding
        })
    }

    /// The thread of a forward of the message with `source` as its headers.
    pub fn forwarding(source: &Headers) -> Option<Self> {
        let id = source.message_id.clone()?;
        let earlier = if source.references.is_empty() {
            &source.in_reply_to
        } else {
            &source.references
        };
        Some(Self {
            in_reply_to: None,
            references: earlier.iter().cloned().chain([id]).collect(),
        })
    }

    /// The thread a saved draft with `headers` was in, if any.
    pub fn saved(headers: &Headers) -> Option<Self> {
        let thread = Self {
            in_reply_to: headers.in_reply_to.first().cloned(),
            references: headers.references.clone(),
        };
        (thread != Self::default()).then_some(thread)
    }

    /// The `Message-ID` of the message answered or forwarded.
    pub fn source(&self) -> Option<&str> {
        let last = self.references.last();
        self.in_reply_to.as_ref().or(last).map(String::as_str)
    }

    /// The message `raw` with the headers of this thread put before its own.
    pub fn head(&self, raw: &[u8]) -> Vec<u8> {
        let answered = self.in_reply_to.as_slice();
        let mut head = header("In-Reply-To", answered);
        head.push_str(&header("References", &self.references));
        [head.as_bytes(), raw].concat()
    }
}

/// A header listing `ids`, one to a line so none grows too long, or nothing without any. The ids
/// come from other people's mail, so what could end the header is left out of them.
fn header(name: &str, ids: &[String]) -> String {
    let safe = |c: &char| c.is_ascii_graphic() && !"<>".contains(*c);
    let ids = ids
        .iter()
        .map(|id| id.chars().filter(safe).collect::<String>())
        .filter(|id| !id.is_empty());
    let mut header = String::new();
    for id in ids {
        let _infallible = write!(header, "\r\n <{id}>");
    }
    if header.is_empty() {
        return header;
    }
    format!("{name}:{}\r\n", header.trim_start_matches("\r\n"))
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    fn headers(id: Option<&str>, references: &[&str], in_reply_to: &[&str]) -> Headers {
        let owned = |ids: &[&str]| ids.iter().map(|&id| id.to_owned()).collect();
        Headers {
            message_id: id.map(str::to_owned),
            references: owned(references),
            in_reply_to: owned(in_reply_to),
            ..Headers::default()
        }
    }

    #[rstest]
    #[case::a_first_message(&[], &[], "In-Reply-To: <c@x>\r\nReferences: <c@x>\r\n")]
    #[case::a_long_thread(
        &["a@x", "b@x"],
        &["b@x"],
        "In-Reply-To: <c@x>\r\nReferences: <a@x>\r\n <b@x>\r\n <c@x>\r\n"
    )]
    #[case::no_references(&[], &["b@x"], "In-Reply-To: <c@x>\r\nReferences: <b@x>\r\n <c@x>\r\n")]
    fn a_reply_refers_to_the_conversation(
        #[case] references: &[&str],
        #[case] in_reply_to: &[&str],
        #[case] head: &str,
    ) {
        let source = headers(Some("c@x"), references, in_reply_to);

        let thread = Thread::answering(&source).expect("a thread");

        assert_eq!(
            String::from_utf8_lossy(&thread.head(b"To: a\r\n")),
            format!("{head}To: a\r\n")
        );
    }

    #[test]
    fn an_id_cannot_add_a_header() {
        let source = headers(Some("c@x>\r\nBcc: <all@x"), &[], &[]);

        let thread = Thread::forwarding(&source).expect("a thread");

        assert_eq!(thread.head(b""), b"References: <c@xBcc:all@x>\r\n");
    }

    #[test]
    fn only_a_message_with_an_id_can_be_answered_and_only_a_reply_is_in_a_thread() {
        assert_eq!(Thread::answering(&headers(None, &["a@x"], &[])), None);
        assert_eq!(Thread::saved(&headers(Some("c@x"), &[], &[])), None);
        assert_eq!(
            Thread::saved(&headers(None, &["a@x"], &["b@x"]))
                .and_then(|t| t.source().map(str::to_owned)),
            Some("b@x".to_owned())
        );
    }
}
