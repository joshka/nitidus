//! A search, answered from envelopes alone where it can be.
//!
//! The language and its dates are pimdir's, parsed by the same parser Himalaya uses, so a search
//! means the same here and on the backend. An envelope can't answer for a message's body: such a
//! search still matches senders and subjects here, and [`Query::is_local`] says to ask the backend.

use io_pimdir::search::fold;
use io_pimdir::search::query::{
    PimdirQuery, PimdirQueryDateRange, PimdirQueryPredicate, PimdirQueryTextField,
};
use jiff::Timestamp;
use jiff::tz::TimeZone;

use crate::mail::{Address, Envelope, HIDDEN};

/// How a search asks for the messages hidden until later, which only nitidus knows.
const LATER: &str = "is:later";

/// A parsed search.
#[derive(Clone, Debug)]
pub struct Query {
    /// The search as typed.
    text: String,

    /// What it asks.
    parsed: PimdirQuery,
}

impl Query {
    /// Parses `text`.
    ///
    /// # Errors
    ///
    /// When it isn't a search, with what the parser stumbled on.
    pub fn parse(text: &str) -> Result<Self, String> {
        let asked = text.replace(LATER, &format!("tag:{HIDDEN}"));
        let parsed = PimdirQuery::parse(&asked).map_err(|error| error.message)?;
        Ok(Self {
            text: text.to_owned(),
            parsed,
        })
    }

    /// The search as typed.
    pub fn text(&self) -> &str {
        &self.text
    }

    /// Whether envelopes answer every part of it.
    pub fn is_local(&self) -> bool {
        self.parsed
            .terms()
            .iter()
            .all(|(term, _)| is_local(&term.predicate))
    }

    /// Whether it asks for hidden messages, which a backend knows nothing of.
    pub fn is_ours(&self) -> bool {
        self.text.contains(LATER)
    }

    /// Whether it holds for `envelope` now. A hidden message is found by what it says or who it is
    /// from, but not by, say, being unread.
    pub fn matches(&self, envelope: &Envelope) -> bool {
        holds(&self.parsed, envelope) && (self.finds_hidden() || !envelope.has_flag(HIDDEN))
    }

    /// Whether hidden messages are among what it finds.
    fn finds_hidden(&self) -> bool {
        let looks_for_one = |predicate: &PimdirQueryPredicate| {
            matches!(
                predicate,
                PimdirQueryPredicate::Text { .. }
                    | PimdirQueryPredicate::Address { .. }
                    | PimdirQueryPredicate::Mid(_)
            )
        };
        let mut terms = self.parsed.terms().into_iter();
        self.is_ours() || terms.any(|(term, _)| looks_for_one(&term.predicate))
    }
}

/// Whether an envelope carries what `predicate` asks about.
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "the language also covers calendars and contacts, which no envelope answers"
)]
fn is_local(predicate: &PimdirQueryPredicate) -> bool {
    match predicate {
        PimdirQueryPredicate::Text { field, .. } => *field == PimdirQueryTextField::Title,
        PimdirQueryPredicate::Address { role, .. } => {
            role.is_some_and(|role| matches!(role.as_str(), "from" | "to"))
        }
        predicate => matches!(
            predicate,
            PimdirQueryPredicate::Flag(_)
                | PimdirQueryPredicate::HasAttachment
                | PimdirQueryPredicate::Date(_)
                | PimdirQueryPredicate::Mid(_)
        ),
    }
}

/// Whether `query` holds for `envelope`.
fn holds(query: &PimdirQuery, envelope: &Envelope) -> bool {
    match query {
        PimdirQuery::And(all) => all.iter().all(|query| holds(query, envelope)),
        PimdirQuery::Or(any) => any.iter().any(|query| holds(query, envelope)),
        PimdirQuery::Not(query) => !holds(query, envelope),
        PimdirQuery::Group(query) => holds(query, envelope),
        PimdirQuery::Term(term) => term_holds(&term.predicate, envelope),
    }
}

/// Whether one condition holds. A word looked for anywhere is looked for in what an envelope has.
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "the language also covers calendars and contacts, which no envelope answers"
)]
fn term_holds(predicate: &PimdirQueryPredicate, envelope: &Envelope) -> bool {
    let subject = |text: &str| contains(envelope.subject.as_deref().unwrap_or_default(), text);
    match predicate {
        PimdirQueryPredicate::Text { field, text } => match field {
            PimdirQueryTextField::Title => subject(&text.text),
            PimdirQueryTextField::Any
            | PimdirQueryTextField::Body
            | PimdirQueryTextField::Attachment
            | PimdirQueryTextField::Place => {
                subject(&text.text) || anyone(&envelope.from, &text.text)
            }
        },
        PimdirQueryPredicate::Address { role, text } => match role.map(|role| role.as_str()) {
            Some("from") => anyone(&envelope.from, &text.text),
            Some("to") => anyone(&envelope.to, &text.text),
            _ => anyone(&envelope.from, &text.text) || anyone(&envelope.to, &text.text),
        },
        PimdirQueryPredicate::Flag(flag) => envelope.has_flag(flag),
        PimdirQueryPredicate::HasAttachment => envelope.has_attachment == Some(true),
        PimdirQueryPredicate::Date(range) => within(range, envelope),
        PimdirQueryPredicate::Mid(id) => envelope.message_id.as_deref() == Some(id),
        _ => false,
    }
}

/// Whether the envelope was sent within `range`, counted from now in the local time zone.
fn within(range: &PimdirQueryDateRange, envelope: &Envelope) -> bool {
    let Some(sent) = envelope.date.map(Timestamp::as_second) else {
        return false;
    };
    let (start, end) = range.bounds(Timestamp::now().as_second(), &TimeZone::system());
    start.is_none_or(|start| sent >= start) && end.is_none_or(|end| sent < end)
}

/// Whether any of `people` has `wanted` in their name or address.
fn anyone(people: &[Address], wanted: &str) -> bool {
    people.iter().any(|person| {
        contains(&person.email, wanted)
            || contains(person.name.as_deref().unwrap_or_default(), wanted)
    })
}

/// Whether `text` holds `wanted`, whatever the case and accents.
fn contains(text: &str, wanted: &str) -> bool {
    fold::text(text).contains(&fold::text(wanted))
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;
    use crate::mail::fixtures::envelope;

    #[rstest]
    #[case::sender("from:ada", true)]
    #[case::sender_address("from:x.test", true)]
    #[case::accents_and_case("subject:REUNION", true)]
    #[case::phrase("subject:\"budget réunion\"", true)]
    #[case::read("is:unread", false)]
    #[case::flagged("is:flagged", true)]
    #[case::either("(from:bo or from:ada) is:flagged", true)]
    #[case::not("from:ada not is:flagged", false)]
    #[case::minus("from:ada -subject:budget", false)]
    #[case::old("date:..2021-01-01", true)]
    #[case::recent("date:2d", false)]
    #[case::a_word_anywhere("budget", true)]
    fn a_search_is_answered_from_the_envelope(#[case] text: &str, #[case] expected: bool) {
        let envelope = envelope("1", "Ada", "Budget réunion", 3, &["seen", "flagged"]);

        let query = Query::parse(text).expect("a search");

        assert_eq!(query.matches(&envelope), expected);
    }

    #[rstest]
    #[case::headers("from:ada is:unread has:attachment date:2d", true)]
    #[case::words("budget", false)]
    #[case::body("body:budget", false)]
    #[case::one_part_is_enough("from:ada or body:budget", false)]
    fn a_search_of_bodies_needs_the_backend(#[case] text: &str, #[case] local: bool) {
        assert_eq!(Query::parse(text).expect("a search").is_local(), local);
    }

    #[test]
    fn what_is_not_a_search_says_why() {
        let error = Query::parse("form:ada").expect_err("a typo");

        assert!(error.contains("form"), "{error}");
    }
}
