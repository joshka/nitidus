//! Subjects as the list shows them. Notification mail buries what matters under boilerplate, so
//! `[orchard/api] Run failed: CI - main (a1b2c3d)` is shown as `api FAIL CI - main`, and a trailing
//! `(PR #482)` moves to the right edge. The reader still shows the subject as it was sent.

use ratatui::prelude::*;

use super::theme;

/// A subject taken apart.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Subject<'a> {
    /// The repository or list named in leading brackets, without its owner.
    pub source: Option<&'a str>,

    /// The outcome of a CI run.
    pub outcome: Option<Outcome>,

    /// What is left to read.
    pub text: &'a str,

    /// The pull request or issue number, `#` included.
    pub number: Option<&'a str>,
}

/// How a CI run ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// It succeeded.
    Pass,

    /// It failed.
    Fail,
}

impl<'a> Subject<'a> {
    /// Takes `subject` apart; one that matches no pattern comes back whole.
    pub fn parse(subject: &'a str) -> Self {
        let text = without_reply_prefixes(subject);
        let (source, text) = split_source(text);
        let (outcome, text) = split_outcome(text);
        let (text, number) = split_number(text);
        let text = if outcome.is_some() {
            without_commit(text)
        } else {
            text
        };
        Self {
            source,
            outcome,
            text,
            number,
        }
    }

    /// The subject as spans, its text in `style`, without the number.
    pub fn spans(&self, style: Style) -> Vec<Span<'static>> {
        let t = theme();
        let mut spans = Vec::new();
        if let Some(source) = self.source {
            spans.push(Span::styled(
                format!("{source} "),
                Style::new().fg(t.unread),
            ));
        }
        if let Some(outcome) = self.outcome {
            let (word, color) = match outcome {
                Outcome::Pass => ("PASS ", t.ok),
                Outcome::Fail => ("FAIL ", t.error),
            };
            let style = Style::new().fg(color).add_modifier(Modifier::BOLD);
            spans.push(Span::styled(word, style));
        }
        spans.push(Span::styled(self.text.to_owned(), style));
        spans
    }
}

/// `subject` without its leading `Re:` and `Fwd:`s, which the thread view shows better.
fn without_reply_prefixes(subject: &str) -> &str {
    let prefix = ["re:", "fwd:", "fw:"].into_iter().find(|prefix| {
        subject
            .get(..prefix.len())
            .is_some_and(|start| start.eq_ignore_ascii_case(prefix))
    });
    prefix.map_or(subject, |prefix| {
        without_reply_prefixes(subject[prefix.len()..].trim_start())
    })
}

/// A leading `[owner/name]` or `[list]` as its last part, and the rest.
fn split_source(text: &str) -> (Option<&str>, &str) {
    let split = text
        .strip_prefix('[')
        .and_then(|rest| rest.split_once("] "))
        .filter(|(source, rest)| !source.is_empty() && !rest.is_empty());
    split.map_or((None, text), |(source, rest)| {
        (source.rsplit('/').next(), rest)
    })
}

/// A leading `Run failed:` or `Run succeeded:`, and the rest.
fn split_outcome(text: &str) -> (Option<Outcome>, &str) {
    let outcomes = [
        ("Run failed: ", Outcome::Fail),
        ("Run succeeded: ", Outcome::Pass),
    ];
    let found = outcomes
        .into_iter()
        .find_map(|(prefix, outcome)| Some((Some(outcome), text.strip_prefix(prefix)?)));
    found.unwrap_or((None, text))
}

/// The text before a trailing `(PR #482)`, `(Issue #7)` or `(#9)`, and its number.
fn split_number(text: &str) -> (&str, Option<&str>) {
    let split = text
        .strip_suffix(')')
        .and_then(|rest| rest.rsplit_once(" ("))
        .and_then(|(rest, inside)| {
            let at = inside.find('#')?;
            let digits = &inside[at + 1..];
            let is_number = !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit());
            is_number.then_some((rest, Some(&inside[at..])))
        });
    split.unwrap_or((text, None))
}

/// The text before a trailing `(a1b2c3d)`.
fn without_commit(text: &str) -> &str {
    let split = text
        .strip_suffix(')')
        .and_then(|rest| rest.rsplit_once(" ("))
        .filter(|(_, hash)| hash.len() >= 7 && hash.bytes().all(|b| b.is_ascii_hexdigit()));
    split.map_or(text, |(rest, _)| rest)
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    #[rstest]
    #[case::ci_run(
        "[orchard/api] Run failed: CI - main (a1b2c3d)",
        Some("api"),
        Some(Outcome::Fail),
        "CI - main",
        None
    )]
    #[case::pull_request(
        "Re: [orchard/web] Bump vite (PR #772)",
        Some("web"),
        None,
        "Bump vite",
        Some("#772")
    )]
    #[case::mailing_list("Fwd: Re: [announce] Meeting", Some("announce"), None, "Meeting", None)]
    #[case::ordinary("Weekend hike?", None, None, "Weekend hike?", None)]
    #[case::parentheses_stay("Lunch (Friday)", None, None, "Lunch (Friday)", None)]
    #[case::only_brackets("[draft] ", None, None, "[draft] ", None)]
    #[case::multibyte("ré: né", None, None, "ré: né", None)]
    fn a_subject_comes_apart_only_where_a_pattern_matches(
        #[case] subject: &str,
        #[case] source: Option<&str>,
        #[case] outcome: Option<Outcome>,
        #[case] text: &str,
        #[case] number: Option<&str>,
    ) {
        assert_eq!(
            Subject::parse(subject),
            Subject {
                source,
                outcome,
                text,
                number
            }
        );
    }
}
