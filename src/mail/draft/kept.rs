//! Starting a draft from the local copy, when Himalaya can't be asked for a template.
//!
//! Himalaya connects before it makes even an empty template. This follows its rules for the
//! recipients, subject and quote, so a draft begun offline reads like any other.

use super::{ReplyScope, Template, TemplateAttachment};
use crate::mail::Message;
use crate::mail::envelope::Address;

/// The width the text of an HTML message is laid out at to be quoted.
const QUOTE_WIDTH: usize = 72;

impl Template {
    /// An empty template from `sender`.
    pub fn blank(sender: Option<Address>) -> Self {
        Self {
            from: sender,
            ..Self::default()
        }
    }

    /// The template of a reply to `source`.
    pub fn reply(source: &Message, scope: ReplyScope, sender: Option<Address>) -> Self {
        let headers = &source.headers;
        let to = if headers.reply_to.is_empty() {
            headers.from.clone()
        } else {
            headers.reply_to.clone()
        };
        let cc = match scope {
            ReplyScope::Sender => Vec::new(),
            ReplyScope::All => others(source, to.iter().chain(&sender)),
        };
        Self {
            to,
            cc,
            subject: Some(prefixed("Re: ", headers.subject.as_deref())),
            body: quote(source),
            ..Self::blank(sender)
        }
    }

    /// The template of a forward of `source`.
    pub fn forward(source: &Message, sender: Option<Address>) -> Self {
        let named = |name: &str| TemplateAttachment {
            filename: Some(name.to_owned()),
        };
        Self {
            subject: Some(prefixed("Fwd: ", source.headers.subject.as_deref())),
            body: quote(source),
            attachments: source.attachments().map(named).collect(),
            ..Self::blank(sender)
        }
    }
}

/// Whom `source` went to besides those in `already`, each once.
fn others<'a>(source: &Message, already: impl Iterator<Item = &'a Address>) -> Vec<Address> {
    let mut seen: Vec<String> = already.map(|a| a.email.to_ascii_lowercase()).collect();
    let mut others = Vec::new();
    for address in source.headers.to.iter().chain(&source.headers.cc) {
        let email = address.email.to_ascii_lowercase();
        if !seen.contains(&email) {
            seen.push(email);
            others.push(address.clone());
        }
    }
    others
}

/// `subject` starting with `prefix`, unless it already does.
fn prefixed(prefix: &str, subject: Option<&str>) -> String {
    let subject = subject.unwrap_or_default();
    let start = subject.trim_start().get(..prefix.trim_end().len());
    if start.is_some_and(|start| start.eq_ignore_ascii_case(prefix.trim_end())) {
        subject.to_owned()
    } else {
        format!("{prefix}{subject}")
    }
}

/// The text of `source`, quoted.
fn quote(source: &Message) -> String {
    let body = source.body(QUOTE_WIDTH);
    let quoted = body.trim().lines().map(|line| {
        let gap = if line.is_empty() || line.starts_with('>') {
            ""
        } else {
            " "
        };
        format!(">{gap}{line}\n")
    });
    quoted.collect()
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;
    use crate::mail::fixtures::message;

    fn address(email: &str) -> Address {
        Address {
            name: None,
            email: email.to_owned(),
        }
    }

    #[rstest]
    #[case::plain(Some("Hi"), "Re: Hi")]
    #[case::already(Some("RE: Hi"), "RE: Hi")]
    #[case::a_word_that_starts_the_same(Some("Ready"), "Re: Ready")]
    #[case::none(None, "Re: ")]
    fn a_reply_is_marked_once(#[case] subject: Option<&str>, #[case] marked: &str) {
        assert_eq!(prefixed("Re: ", subject), marked);
    }

    #[test]
    fn a_reply_to_all_leaves_out_the_writer_and_repeats() {
        let mut source = message("7", "Hi", "One\n\n> two");
        source.headers.reply_to = vec![address("list@x.test")];
        source.headers.cc = vec![
            address("RAE@x.test"),
            address("bo@x.test"),
            address("Bo@x.test"),
        ];

        let reply = Template::reply(&source, ReplyScope::All, Some(address("rae@x.test")));

        let emails = |list: &[Address]| list.iter().map(|a| a.email.clone()).collect::<Vec<_>>();
        assert_eq!(emails(&reply.to), ["list@x.test"]);
        assert_eq!(emails(&reply.cc), ["bo@x.test"]);
        assert_eq!(reply.body, "> One\n>\n>> two\n");
    }

    #[test]
    fn a_forward_names_what_it_will_carry() {
        let forward = Template::forward(&message("7", "Hi", "One"), None);

        let names: Vec<_> = forward.attachments.iter().map(|a| &a.filename).collect();
        assert_eq!(names, [&Some("notes.pdf".to_owned())]);
        assert_eq!(forward.subject.as_deref(), Some("Fwd: Hi"));
    }
}
