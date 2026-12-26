//! What a message is most likely opened for: a code to copy, a page to open, a list to leave. Read
//! from its text alone, so nothing is fetched and nothing happens until the user asks.

use super::Message;

/// Something the message invites.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Suggestion {
    /// Say whether to come to an event.
    Answer,

    /// Copy a sign-in code.
    CopyCode(String),

    /// Open a page, described by what it is.
    Open {
        /// What the page is ("PR #482").
        what: String,

        /// Its address.
        url: String,
    },

    /// Open the page that ends a subscription.
    Unsubscribe(String),
}

/// Parts of a URL that say what a page is.
const PAGES: [(&str, &str); 6] = [
    ("/pull/", "PR"),
    ("/issues/", "issue"),
    ("/actions/runs/", "CI run"),
    ("/track", "parcel"),
    ("invoice", "invoice"),
    ("/billing/", "invoice"),
];

impl Suggestion {
    /// What the chip in the header card and the picker say.
    pub fn label(&self) -> String {
        match self {
            Self::Answer => "Answer: yes, maybe or no".to_owned(),
            Self::CopyCode(code) => format!("Copy code {code}"),
            Self::Open { what, .. } => format!("Open {what}"),
            Self::Unsubscribe(_) => "Unsubscribe".to_owned(),
        }
    }
}

/// What `message` invites, most likely first.
pub fn suggestions(message: &Message) -> Vec<Suggestion> {
    let text = message.body(WIDTH);
    let invitation = message.invitation();
    let answerable = invitation.is_some_and(|event| event.can_be_answered());
    let mut found: Vec<Suggestion> = answerable
        .then_some(Suggestion::Answer)
        .into_iter()
        .collect();
    found.extend(code(&text).map(Suggestion::CopyCode));
    let links = message.links();
    let in_body = links.iter().find(|link| leaves_list(link));
    let unsubscribe = message.unsubscribe_link().or_else(|| in_body.cloned());
    let pages = links
        .iter()
        .filter(|link| !leaves_list(link))
        .filter_map(|link| page(link));
    found.extend(pages.take(1));
    found.extend(unsubscribe.map(Suggestion::Unsubscribe));
    found
}

/// The width HTML is rendered at to look for codes, wide enough not to split a sentence.
const WIDTH: usize = 200;

/// A sign-in code: 4 to 8 digits, or 6 to 8 capitals and digits, on a line that says "code" or on
/// the line after it.
fn code(text: &str) -> Option<String> {
    let lines: Vec<&str> = text
        .lines()
        .filter(|line| !line.trim().is_empty())
        .collect();
    let after = lines
        .iter()
        .enumerate()
        .filter(|(_, line)| mentions_code(line))
        .flat_map(|(index, _)| lines[index..].iter().take(2));
    after
        .flat_map(|line| line.split(|c: char| !c.is_alphanumeric()))
        .find(|word| is_code(word))
        .map(str::to_owned)
}

/// Whether `line` speaks of a sign-in code rather than, say, source code.
fn mentions_code(line: &str) -> bool {
    let line = line.to_lowercase();
    [
        "verification code",
        "sign-in code",
        "login code",
        "security code",
        "your code",
        "passcode",
    ]
    .iter()
    .any(|phrase| line.contains(phrase))
}

/// Whether `word` has the shape of a sign-in code.
fn is_code(word: &str) -> bool {
    let digits = word.bytes().filter(u8::is_ascii_digit).count();
    let capitals = word.bytes().filter(u8::is_ascii_uppercase).count();
    let only_digits = digits == word.len() && (4..=8).contains(&digits);
    let mixed = digits > 0 && digits + capitals == word.len() && (6..=8).contains(&word.len());
    only_digits || mixed
}

/// The page `link` leads to, when its address says what it is.
fn page(link: &str) -> Option<Suggestion> {
    let (part, name) = PAGES.into_iter().find(|(part, _)| link.contains(part))?;
    let number: String = link
        .split(part)
        .nth(1)
        .unwrap_or_default()
        .chars()
        .take_while(char::is_ascii_digit)
        .collect();
    let what = if matches!(name, "PR" | "issue") && !number.is_empty() {
        format!("{name} #{number}")
    } else {
        name.to_owned()
    };
    Some(Suggestion::Open {
        what,
        url: link.to_owned(),
    })
}

/// Whether `link` ends a subscription.
fn leaves_list(link: &str) -> bool {
    let link = link.to_lowercase();
    ["unsubscribe", "opt-out", "optout"]
        .iter()
        .any(|word| link.contains(word))
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;
    use crate::mail::fixtures::message;

    #[rstest]
    #[case::digits("Your verification code is 482913.", Some("482913"))]
    #[case::next_line("Your sign-in code:\n\n  7F3K9Q\n", Some("7F3K9Q"))]
    #[case::source_code("The code in 2024 was longer", None)]
    #[case::no_code("Order 482913 has shipped", None)]
    fn a_code_is_found_only_where_the_text_speaks_of_one(
        #[case] text: &str,
        #[case] expected: Option<&str>,
    ) {
        assert_eq!(code(text).as_deref(), expected);
    }

    #[test]
    fn a_page_comes_before_unsubscribing() {
        let text = "https://x.test/unsubscribe/9\nhttps://x.test/a/pull/482";

        let labels: Vec<String> = suggestions(&message("1", "PR", text))
            .iter()
            .map(Suggestion::label)
            .collect();

        assert_eq!(labels, ["Open PR #482", "Unsubscribe"]);
    }
}
