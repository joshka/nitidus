//! Rules: what to do by itself with mail a search matches.

use std::fmt;

use serde::Deserialize;

use super::Query;
use crate::mail::Envelope;

/// A rule from the settings.
#[derive(Clone, Debug, Deserialize)]
#[serde(try_from = "Written")]
pub struct Rule {
    /// Which messages it is for.
    pub query: Query,

    /// What it does with them.
    pub deeds: Vec<Deed>,
}

/// One thing a rule does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Deed {
    /// Marks them read.
    Read,

    /// Flags them.
    Flag,

    /// Moves them to the archive.
    Archive,

    /// Moves them to the trash.
    Delete,

    /// Moves them to the mailbox of this name.
    Move(String),
}

/// A rule as the settings file spells it.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Written {
    /// The search.
    #[serde(rename = "match")]
    query: String,

    /// The deeds, by name.
    #[serde(rename = "do")]
    deeds: Vec<String>,
}

impl TryFrom<Written> for Rule {
    type Error = String;

    fn try_from(written: Written) -> Result<Self, String> {
        let query = Query::parse(&written.query)?;
        if !query.is_local() || query.is_ours() {
            return Err(format!(
                "a rule can look at from:, to:, subject:, is:, has: and date:, not all of “{}”",
                written.query
            ));
        }
        let deeds: Vec<Deed> = written
            .deeds
            .iter()
            .map(|deed| Deed::parse(deed))
            .collect::<Result<_, _>>()?;
        if deeds.is_empty() || deeds.iter().filter(|deed| deed.files()).count() > 1 {
            return Err("a rule does something, and moves a message once at most".to_owned());
        }
        Ok(Self { query, deeds })
    }
}

impl Deed {
    /// The deed `text` names.
    fn parse(text: &str) -> Result<Self, String> {
        match text {
            "read" => Ok(Self::Read),
            "flag" => Ok(Self::Flag),
            "archive" => Ok(Self::Archive),
            "delete" => Ok(Self::Delete),
            _ => text
                .strip_prefix("move:")
                .map(|mailbox| Self::Move(mailbox.trim().to_owned()))
                .ok_or_else(|| {
                    format!("“{text}” is not one of read, flag, archive, delete, move:Mailbox")
                }),
        }
    }

    /// Whether it takes the message out of the mailbox.
    pub fn files(&self) -> bool {
        match self {
            Self::Archive | Self::Delete | Self::Move(_) => true,
            Self::Read | Self::Flag => false,
        }
    }
}

impl fmt::Display for Deed {
    /// As the settings file spells it.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Read => f.write_str("read"),
            Self::Flag => f.write_str("flag"),
            Self::Archive => f.write_str("archive"),
            Self::Delete => f.write_str("delete"),
            Self::Move(mailbox) => write!(f, "move:{mailbox}"),
        }
    }
}

/// What `rules` say to do with `envelope`: every rule that matches adds to it, but only the first
/// that moves it does so.
pub fn deeds_for<'a>(rules: &'a [Rule], envelope: &Envelope) -> Vec<&'a Deed> {
    let mut deeds: Vec<&Deed> = Vec::new();
    let matching = rules.iter().filter(|rule| rule.query.matches(envelope));
    for deed in matching.flat_map(|rule| &rule.deeds) {
        let moved = deed.files() && deeds.iter().any(|deed| deed.files());
        if !moved && !deeds.contains(&deed) {
            deeds.push(deed);
        }
    }
    deeds
}

#[cfg(test)]
mod tests {
    use indoc::indoc;
    use rstest::rstest;

    use super::*;
    use crate::mail::fixtures::envelope;

    /// The rule `text` spells.
    fn rule(text: &str) -> Result<Rule, String> {
        toml::from_str(text).map_err(|error| error.to_string())
    }

    #[test]
    fn rules_add_up_but_only_the_first_move_counts() {
        let rules = [
            "match = 'from:ada'\ndo = ['read']",
            "match = 'subject:engine'\ndo = ['move:Engines', 'flag']",
            "match = 'from:ada'\ndo = ['archive']",
            "match = 'from:grace'\ndo = ['delete']",
        ]
        .map(|text| rule(text).expect("a rule"));

        let deeds = deeds_for(&rules, &envelope("1", "Ada", "The engine", 1, &[]));

        let deeds: Vec<String> = deeds.into_iter().map(ToString::to_string).collect();
        assert_eq!(deeds, ["read", "move:Engines", "flag"]);
    }

    #[rstest]
    #[case::unknown_deed("match = 'from:ada'\ndo = ['shred']", "shred")]
    #[case::two_moves("match = 'from:ada'\ndo = ['archive', 'delete']", "once at most")]
    #[case::nothing_to_do("match = 'from:ada'\ndo = []", "does something")]
    #[case::the_body_is_not_there_yet("match = 'body:invoice'\ndo = ['flag']", "body:invoice")]
    #[case::misspelled(
        indoc! {"
            match = 'from:ada'
            does = ['flag']"},
        "does"
    )]
    fn a_rule_that_cannot_work_is_refused(#[case] text: &str, #[case] why: &str) {
        let error = rule(text).expect_err("a refusal");

        assert!(error.contains(why), "{error}");
    }
}
