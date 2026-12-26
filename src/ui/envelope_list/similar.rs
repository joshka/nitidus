//! Messages like the selected one, as groups to mark at once: the same sender, the same list or
//! repository, the same conversation, and the usual broad sweeps.

use super::EnvelopeList;
use crate::mail::{Envelope, Keyword};

/// Messages that belong together, and what they have in common.
#[derive(Debug, PartialEq, Eq)]
pub struct Group {
    /// What they have in common, as the picker says it.
    pub name: String,

    /// Their ids.
    pub ids: Vec<String>,
}

impl EnvelopeList {
    /// The groups the selected envelope belongs to, then every read message and everything older.
    /// Only listed envelopes count; a group with nothing but the selected one is left out.
    pub fn similar(&self) -> Vec<Group> {
        let Some(current) = self.current() else {
            return Vec::new();
        };
        let mut groups = vec![
            self.group(format!("From {}", current.sender()), |envelope| {
                envelope.sender() == current.sender()
            }),
        ];
        if let Some(source) = source(current) {
            groups.push(self.group(format!("In {source}"), |envelope| {
                self::source(envelope) == Some(source)
            }));
        }
        let topic = topic(current);
        groups.push(self.group(format!("About “{topic}”"), |envelope| {
            self::topic(envelope) == topic
        }));
        groups.push(self.group("Everything already read".into(), |envelope| {
            envelope.has(Keyword::Seen) && !envelope.has(Keyword::Flagged)
        }));
        groups.push(self.group("This and everything older".into(), |envelope| {
            envelope.date <= current.date
        }));
        groups.retain(|group| group.ids.len() > 1);
        groups
    }

    /// The listed envelopes `belongs` picks, as a group called `name`.
    fn group(&self, name: String, belongs: impl Fn(&Envelope) -> bool) -> Group {
        let listed = self.envelopes.iter().chain(self.bundles.hidden());
        let members = listed.filter(|envelope| belongs(envelope));
        Group {
            name,
            ids: members.map(|envelope| envelope.id.clone()).collect(),
        }
    }
}

/// The list or repository a subject names in leading brackets.
fn source(envelope: &Envelope) -> Option<&str> {
    let subject = topic(envelope);
    let (source, _) = subject.strip_prefix('[')?.split_once(']')?;
    Some(source)
}

/// The subject without its leading `Re:`s, which a whole conversation shares.
fn topic(envelope: &Envelope) -> &str {
    let mut subject = envelope.subject_or_placeholder();
    while let Some(rest) = subject
        .strip_prefix("Re: ")
        .or_else(|| subject.strip_prefix("Fwd: "))
    {
        subject = rest;
    }
    subject
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mail::fixtures::envelope;

    #[test]
    fn groups_share_a_sender_a_source_or_a_topic() {
        let mut list = EnvelopeList::default();
        list.show(
            vec![
                envelope("1", "Ada", "Re: [o/api] Loops", 9, &["seen"]),
                envelope("2", "Bo", "[o/api] Loops", 8, &["seen"]),
                envelope("3", "Ada", "Lunch", 7, &[]),
            ],
            super::super::Keep::Top,
        );

        let groups: Vec<String> = list
            .similar()
            .iter()
            .map(|group| format!("{}: {}", group.name, group.ids.join(",")))
            .collect();

        assert_eq!(
            groups,
            [
                "From Ada: 1,3",
                "In o/api: 1,2",
                "About “[o/api] Loops”: 1,2",
                "Everything already read: 1,2",
                "This and everything older: 1,2,3"
            ]
        );
    }
}
