//! A copy of one mailbox's listing, in the backend's own order, kept up to date by comparing pages.
//!
//! Pages are matched by position, never by date: backends sort by arrival or by header, and a
//! message moved in keeps its old date. A first page that shares any message with the copy tells
//! exactly what arrived and what left above that message. One that shares none can't, and the
//! whole mailbox has to be listed again.

use std::collections::{HashMap, HashSet};

use crate::mail::Envelope;

/// The copy.
#[derive(Clone, Debug, Default)]
pub struct Mirror {
    /// The envelopes, in the backend's order.
    envelopes: Vec<Envelope>,

    /// Whether every message of the mailbox is here.
    pub complete: bool,
}

/// What a page changed.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Merged {
    /// Messages the copy didn't have.
    pub arrived: Vec<Envelope>,

    /// Ids that are gone from the mailbox.
    pub left: Vec<String>,

    /// Whether the page shares nothing with the copy, so what lies between is unknown.
    pub gap: bool,
}

/// A listing of the whole mailbox under way, page by page.
#[derive(Debug, Default)]
pub struct Pass {
    /// The ids listed so far, in order.
    listed: Vec<String>,

    /// How many were listed when the screen last took them up.
    shown: usize,

    /// Whether messages came or went meanwhile. Pages shift then, and one may have slipped between
    /// two, so what wasn't listed isn't taken to be gone.
    pub disturbed: bool,
}

/// Whether something listed is all there is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Extent {
    /// Every message.
    #[default]
    Whole,

    /// The first of more.
    Part,
}

impl Mirror {
    /// A copy holding `envelopes`.
    pub fn new(envelopes: Vec<Envelope>, extent: Extent) -> Self {
        Self {
            envelopes,
            complete: extent == Extent::Whole,
        }
    }

    /// The envelopes, in the backend's order.
    pub fn envelopes(&self) -> &[Envelope] {
        &self.envelopes
    }

    /// Takes a fresh first page, which is the whole mailbox or has pages following it.
    pub fn merge_first(&mut self, page: Vec<Envelope>, extent: Extent) -> Merged {
        let more = extent == Extent::Part;
        let listed: HashSet<&str> = page.iter().map(|envelope| envelope.id.as_str()).collect();
        let last_shared = self
            .envelopes
            .iter()
            .rposition(|envelope| listed.contains(envelope.id.as_str()));
        let gap = more && last_shared.is_none() && !self.envelopes.is_empty();
        let covered = if more {
            last_shared.map_or(0, |index| index + 1)
        } else {
            self.envelopes.len()
        };

        let left: Vec<String> = self.envelopes[..covered]
            .iter()
            .filter(|envelope| !listed.contains(envelope.id.as_str()))
            .map(|envelope| envelope.id.clone())
            .collect();
        let arrived = self.unknown(&page);
        let rest = self.envelopes.split_off(covered);
        self.envelopes = page.into_iter().chain(rest).collect();
        self.complete = !more || (self.complete && !gap);

        Merged { arrived, left, gap }
    }

    /// Takes a later page: known messages are refreshed in place, others go at the end.
    pub fn merge_later(&mut self, page: Vec<Envelope>) -> Merged {
        let arrived = self.unknown(&page);
        let mut fresh: HashMap<String, Envelope> = page
            .into_iter()
            .map(|envelope| (envelope.id.clone(), envelope))
            .collect();
        for envelope in &mut self.envelopes {
            if let Some(newer) = fresh.remove(&envelope.id) {
                *envelope = newer;
            }
        }
        self.envelopes.extend(arrived.iter().cloned());
        Merged {
            arrived,
            ..Merged::default()
        }
    }

    /// Ends a pass over the whole mailbox, or as much of it as is kept: the copy takes the order it
    /// was listed in, and what wasn't listed goes and is answered by id. A disturbed pass only
    /// adds, as what it didn't list may have been missed.
    pub fn finish(&mut self, pass: &Pass, extent: Extent) -> Vec<String> {
        self.complete = extent == Extent::Whole;
        if pass.disturbed {
            return Vec::new();
        }
        let place: HashMap<&str, usize> = pass
            .listed
            .iter()
            .enumerate()
            .map(|(place, id)| (id.as_str(), place))
            .collect();
        let (mut listed, unlisted): (Vec<_>, Vec<_>) = std::mem::take(&mut self.envelopes)
            .into_iter()
            .partition(|envelope| place.contains_key(envelope.id.as_str()));
        listed.sort_by_key(|envelope| place.get(envelope.id.as_str()).copied());
        self.envelopes = listed;
        unlisted.into_iter().map(|envelope| envelope.id).collect()
    }

    /// Makes a confirmed change to the envelopes.
    pub fn update(&mut self, change: impl FnOnce(&mut Vec<Envelope>)) {
        change(&mut self.envelopes);
    }

    /// Those of `page` the copy doesn't have.
    fn unknown(&self, page: &[Envelope]) -> Vec<Envelope> {
        let known: HashSet<&str> = self
            .envelopes
            .iter()
            .map(|envelope| envelope.id.as_str())
            .collect();
        page.iter()
            .filter(|envelope| !known.contains(envelope.id.as_str()))
            .cloned()
            .collect()
    }
}

impl Pass {
    /// Records a page listed.
    pub fn page(&mut self, page: &[Envelope]) {
        self.listed
            .extend(page.iter().map(|envelope| envelope.id.clone()));
    }

    /// Whether the screen should take up what has been listed: once that has doubled. Sorting and
    /// counting a long mailbox again for each of its pages would keep the screen from answering.
    pub fn is_due(&mut self) -> bool {
        let due = self.listed.len() >= self.shown * 2;
        if due {
            self.shown = self.listed.len();
        }
        due
    }

    /// How many messages have been listed.
    pub fn len(&self) -> usize {
        self.listed.len()
    }
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;
    use crate::mail::Keyword;
    use crate::mail::fixtures::envelope;

    /// Envelopes with these ids, all on one day.
    fn listing(ids: &[&str]) -> Vec<Envelope> {
        ids.iter()
            .map(|id| envelope(id, "Ada", id, 1, &[]))
            .collect()
    }

    /// The ids of `envelopes`.
    fn ids(envelopes: &[Envelope]) -> Vec<&str> {
        envelopes
            .iter()
            .map(|envelope| envelope.id.as_str())
            .collect()
    }

    #[rstest]
    #[case::nothing_new(&["5", "4"], &["5", "4", "3", "2"], &[], &[])]
    #[case::arrived(&["6", "5"], &["6", "5", "4", "3", "2"], &["6"], &[])]
    #[case::left(&["5", "3"], &["5", "3", "2"], &[], &["4"])]
    #[case::the_newest_left(&["4", "3"], &["4", "3", "2"], &[], &["5"])]
    #[case::an_old_one_moved_in(&["5", "1", "4"], &["5", "1", "4", "3", "2"], &["1"], &[])]
    fn a_first_page_tells_what_arrived_and_what_left(
        #[case] page: &[&str],
        #[case] after: &[&str],
        #[case] arrived: &[&str],
        #[case] left: &[&str],
    ) {
        let mut mirror = Mirror::new(listing(&["5", "4", "3", "2"]), Extent::Whole);

        let merged = mirror.merge_first(listing(page), Extent::Part);

        assert_eq!(ids(mirror.envelopes()), after);
        assert_eq!(
            (ids(&merged.arrived), merged.left.as_slice()),
            (
                arrived.to_vec(),
                left.iter()
                    .map(ToString::to_string)
                    .collect::<Vec<_>>()
                    .as_slice()
            )
        );
        assert_eq!((merged.gap, mirror.complete), (false, true));
    }

    #[test]
    fn a_page_sharing_nothing_leaves_a_gap_to_list() {
        let mut mirror = Mirror::new(listing(&["2", "1"]), Extent::Whole);

        let merged = mirror.merge_first(listing(&["9", "8"]), Extent::Part);

        assert_eq!((merged.gap, mirror.complete), (true, false));
        assert_eq!(ids(mirror.envelopes()), ["9", "8", "2", "1"]);
    }

    #[test]
    fn a_page_with_none_after_it_is_the_whole_mailbox() {
        let mut mirror = Mirror::new(listing(&["3", "2", "1"]), Extent::Part);

        let merged = mirror.merge_first(listing(&["2"]), Extent::Whole);

        assert_eq!(
            (merged.left, mirror.complete),
            (vec!["3".to_owned(), "1".to_owned()], true)
        );
    }

    #[test]
    fn a_finished_pass_drops_what_it_did_not_list_and_takes_its_order() {
        let mut mirror = Mirror::new(listing(&["3", "2", "1"]), Extent::Part);
        let mut pass = Pass::default();
        for page in [listing(&["4", "1"]), listing(&["3"])] {
            pass.page(&page);
            mirror.merge_later(page);
        }

        let left = mirror.finish(&pass, Extent::Whole);

        assert_eq!(
            (ids(mirror.envelopes()), left),
            (vec!["4", "1", "3"], vec!["2".to_owned()])
        );
    }

    #[test]
    fn a_later_page_refreshes_flags_in_place() {
        let mut mirror = Mirror::new(listing(&["2", "1"]), Extent::Part);

        mirror.merge_later(vec![envelope("1", "Ada", "1", 1, &["seen"])]);

        assert!(mirror.envelopes()[1].has(Keyword::Seen));
    }
}
