//! Bundles: the messages of one conversation, or of one automated sender on one day, folded into a
//! single row. Acting on a folded row acts on everything in it.
//!
//! Folded envelopes leave the list and wait here, so the rest of the list needn't know that some
//! rows are hidden.

use std::collections::{HashMap, HashSet};

use itertools::Itertools as _;
use jiff::civil::Date;

use crate::mail::{Envelope, Keyword};
use crate::ui::dates;

/// What puts envelopes in the same bundle.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
enum Key {
    /// A conversation, by subject.
    Topic(String),

    /// An automated sender's mail of one day, so one key never acts on months of it.
    Sender(String, Option<Date>),
}

/// The bundles of a list.
#[derive(Default)]
pub struct Bundles {
    /// Whether bundles are on.
    pub on: bool,

    /// The bundles the user unfolded.
    open: HashSet<Key>,

    /// Each envelope's bundle, for those in one.
    keys: HashMap<String, Key>,

    /// Folded envelopes, by the id of the row standing for them.
    folded: HashMap<String, Vec<Envelope>>,
}

/// Each bundle's messages but its newest, while folding.
type Members = HashMap<Key, Vec<Envelope>>;

/// What a folded row stands for.
pub struct Summary {
    /// How many messages, the row's own included.
    pub count: usize,

    /// Whether any folded message is unread.
    pub unread: bool,

    /// The different subjects; empty for a conversation, which has one.
    pub subjects: Vec<String>,
}

impl Bundles {
    /// Folds every bundle the user unfolded.
    pub fn close_all(&mut self) {
        self.open.clear();
    }

    /// Switches bundles on or off, folding every one again.
    pub fn toggle(&mut self) -> bool {
        self.on = !self.on;
        self.open.clear();
        self.on
    }

    /// Unfolds or folds the bundle `envelope` is in, answering the id its row goes by.
    pub fn toggle_fold(&mut self, envelope: &Envelope) -> Option<String> {
        let key = self.keys.get(&envelope.id)?.clone();
        if !self.open.remove(&key) {
            self.open.insert(key);
        }
        Some(envelope.id.clone())
    }

    /// Every folded envelope.
    pub fn hidden(&self) -> impl Iterator<Item = &Envelope> {
        self.folded.values().flatten()
    }

    /// Every folded envelope, to edit.
    pub fn hidden_mut(&mut self) -> impl Iterator<Item = &mut Envelope> {
        self.folded.values_mut().flatten()
    }

    /// The ids `envelope`'s row stands for: its own, then those folded under it.
    pub fn with_folded(&self, envelope: &Envelope) -> Vec<String> {
        let folded = self.folded.get(&envelope.id).into_iter().flatten();
        std::iter::once(envelope)
            .chain(folded)
            .map(|envelope| envelope.id.clone())
            .collect()
    }

    /// The id of the row showing `id`: its own, or the bundle's it is folded in.
    pub fn shown_as(&self, id: String) -> String {
        let row = self
            .folded
            .iter()
            .find(|(_, folded)| folded.iter().any(|envelope| envelope.id == id));
        row.map_or(id, |(row, _)| row.clone())
    }

    /// Drops every folded envelope, before the list is replaced.
    pub fn forget(&mut self) {
        self.folded.clear();
    }

    /// Puts every folded envelope back in `envelopes`, to be arranged again.
    pub fn unfold_into(&mut self, envelopes: &mut Vec<Envelope>) {
        envelopes.extend(self.folded.drain().flat_map(|(_, folded)| folded));
    }

    /// Bundles `envelopes`, sorted newest first: each bundle takes the place of its newest, folded
    /// or with the rest under it. Answers each remaining envelope's depth.
    pub fn fold(&mut self, envelopes: &mut Vec<Envelope>) -> Vec<u8> {
        self.keys.clear();
        if !self.on {
            return vec![0; envelopes.len()];
        }
        self.keys = keys(envelopes);
        let mut members = Members::new();
        let mut rows = Vec::new();
        for envelope in envelopes.drain(..) {
            let key = self.keys.get(&envelope.id);
            if let Some(rest) = key.and_then(|key| members.get_mut(key)) {
                rest.push(envelope);
            } else {
                members.extend(key.map(|key| (key.clone(), Vec::new())));
                rows.push(envelope);
            }
        }
        rows.into_iter()
            .flat_map(|row| self.place(row, &mut members, envelopes))
            .collect()
    }

    /// Puts `row` in `envelopes`, with the rest of its bundle after it when that is unfolded and
    /// hidden when not. Answers the depth of each envelope placed.
    fn place(
        &mut self,
        row: Envelope,
        members: &mut Members,
        envelopes: &mut Vec<Envelope>,
    ) -> Vec<u8> {
        let key = self.keys.get(&row.id);
        let rest = key.and_then(|key| members.remove(key)).unwrap_or_default();
        let unfolded = key.is_some_and(|key| self.open.contains(key));
        let id = row.id.clone();
        let mut depth = vec![0];
        envelopes.push(row);
        if unfolded {
            depth.resize(rest.len() + 1, 1);
            envelopes.extend(rest);
        } else if !rest.is_empty() {
            self.folded.insert(id, rest);
        }
        depth
    }

    /// What `envelope`'s row stands for, when others are folded under it.
    pub fn summary(&self, envelope: &Envelope) -> Option<Summary> {
        let folded = self.folded.get(&envelope.id).filter(|f| !f.is_empty())?;
        let subjects = match self.keys.get(&envelope.id) {
            Some(Key::Sender(..)) => std::iter::once(envelope)
                .chain(folded)
                .map(|envelope| topic(envelope).to_owned())
                .unique()
                .collect(),
            Some(Key::Topic(_)) | None => Vec::new(),
        };
        Some(Summary {
            count: folded.len() + 1,
            unread: folded.iter().any(|envelope| !envelope.has(Keyword::Seen)),
            subjects,
        })
    }
}

/// The bundle each envelope belongs in, for bundles of two or more. A conversation wins over a
/// sender, so a person's reply on a pull request stays with it.
fn keys(envelopes: &[Envelope]) -> HashMap<String, Key> {
    let topics = envelopes.iter().map(topic).counts();
    let key = |envelope: &Envelope| {
        let topic = topic(envelope);
        if topics[topic] > 1 {
            return Some(Key::Topic(topic.to_owned()));
        }
        let day = envelope.date.map(|date| dates::local(date).date());
        is_automated(envelope).then(|| Key::Sender(envelope.sender().to_owned(), day))
    };
    let keyed: Vec<(String, Key)> = envelopes
        .iter()
        .filter_map(|envelope| Some((envelope.id.clone(), key(envelope)?)))
        .collect();
    let sizes = keyed.iter().map(|(_, key)| key.clone()).counts();
    keyed
        .into_iter()
        .filter(|(_, key)| sizes[key] > 1)
        .collect()
}

/// Whether a program sent `envelope`: a bot's name, or an address nobody reads. A person whose
/// mail comes through a notification address is not a bot.
fn is_automated(envelope: &Envelope) -> bool {
    let sender = envelope.from.first();
    let address = sender.map_or_default(|from| from.to_string().to_lowercase());
    envelope.sender().ends_with("[bot]")
        || ["noreply@", "no-reply@", "donotreply@"]
            .iter()
            .any(|part| address.contains(part))
}

/// The subject without leading `Re:`s, which a conversation shares.
fn topic(envelope: &Envelope) -> &str {
    let mut subject = envelope.subject_or_placeholder();
    while let Some(rest) = subject.strip_prefix("Re: ") {
        subject = rest;
    }
    subject
}

#[cfg(test)]
mod tests {
    use crate::mail::Envelope;
    use crate::mail::fixtures::envelope;
    use crate::ui::envelope_list::{EnvelopeList, Keep};

    /// One conversation, one bot's mail and one other message.
    fn mail() -> Vec<Envelope> {
        vec![
            envelope("1", "ci[bot]", "Run 1", 9, &[]),
            envelope("2", "Ada", "Re: Loops", 8, &["seen"]),
            envelope("3", "ci[bot]", "Run 2", 9, &[]),
            envelope("4", "Bo", "Loops", 6, &["seen"]),
            envelope("5", "Cy", "Lunch", 5, &["seen"]),
        ]
    }

    /// A list bundled with one conversation, one bot and one other message.
    fn bundled() -> EnvelopeList {
        let mut list = EnvelopeList::default();
        list.show(mail(), Keep::Top);
        list.toggle_bundles();
        list
    }

    /// The ids of the rows shown.
    fn rows(list: &EnvelopeList) -> Vec<&str> {
        list.envelopes
            .iter()
            .map(|envelope| envelope.id.as_str())
            .collect()
    }

    #[test]
    fn a_folded_row_counts_and_acts_for_everything_in_it() {
        let list = bundled();

        assert_eq!(rows(&list), ["1", "2", "5"]);
        assert_eq!((list.len(), list.unread()), (5, 2));
        assert_eq!(list.targets(), ["1", "3"]);
    }

    #[test]
    fn unfolding_shows_the_rest_under_the_row_and_folding_hides_it_again() {
        let mut list = bundled();

        list.toggle_fold();
        let open: Vec<String> = rows(&list).iter().map(ToString::to_string).collect();
        list.toggle_fold();

        assert_eq!(open, ["1", "3", "2", "5"]);
        assert_eq!(rows(&list), ["1", "2", "5"]);
    }

    #[test]
    fn a_bots_mail_from_another_day_stays_out_of_the_bundle() {
        let mut list = EnvelopeList::default();
        let runs = vec![
            envelope("1", "ci[bot]", "Run 1", 9, &[]),
            envelope("2", "ci[bot]", "Run 2", 8, &[]),
        ];
        list.show(runs, Keep::Top);

        list.toggle_bundles();

        assert_eq!(rows(&list), ["1", "2"]);
    }

    #[test]
    fn removing_a_folded_bundle_takes_all_of_it() {
        let mut list = bundled();

        let archived = list.targets();
        let left = mail()
            .into_iter()
            .filter(|envelope| !archived.contains(&envelope.id));
        list.show(left.collect(), Keep::Place);

        assert_eq!((rows(&list), list.len()), (vec!["2", "5"], 3));
    }
}
