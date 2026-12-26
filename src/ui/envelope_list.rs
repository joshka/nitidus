//! The envelope list's state: the envelopes in display order, the selection, marks, paging and
//! the thread view. [`view`] draws it.

mod bundles;
mod layout;
mod row;
mod similar;
mod threads;
mod view;

use std::collections::{HashMap, HashSet};

use itertools::Itertools as _;

use self::bundles::Bundles;
use super::layout::PaneFocus;
use super::movement::{Movement, Navigate};
use crate::mail::{Envelope, FlagChange, Keyword};
use crate::model::Extent;
use crate::settings::ListSettings;

/// The envelope list.
#[derive(Default)]
pub struct EnvelopeList {
    /// The envelopes in display order: newest first, or by thread.
    envelopes: Vec<Envelope>,

    /// Each envelope's thread depth, all zero outside the thread view.
    depth: Vec<u8>,

    /// The index of the selected envelope.
    selected: usize,

    /// The first line drawn, in the layout's lines.
    offset: usize,

    /// How many lines of rows were last drawn.
    height: usize,

    /// What stays in view.
    keeps: InView,

    /// Whether keys move the list's selection.
    pub focus: PaneFocus,

    /// The mailbox's name, shown in the header.
    pub title: String,

    /// The active search, shown in the header.
    pub search: Option<String>,

    /// What is loading, if anything.
    pub loading: Loading,

    /// Why nothing could be listed, shown in place of the rows.
    pub trouble: Option<String>,

    /// The ids of marked envelopes, which actions act on instead of the selection.
    marked: HashSet<String>,

    /// Whether replies are grouped under their parents.
    threaded: bool,

    /// The bundles, and the envelopes folded away in them.
    bundles: Bundles,

    /// Whether each envelope takes one line instead of two and a gap.
    compact: bool,

    /// Whether the list is wide enough to lay rows out as columns, under a title bar.
    pub columns: bool,

    /// How subjects are shown.
    subjects: Subjects,

    /// Whether every message of the mailbox or search is listed.
    pub extent: Extent,

    /// What to call each mailbox, by id, on rows drawn from several.
    pub places: HashMap<String, String>,

    /// The names of the other mailboxes holding each message, by `Message-ID`.
    pub labels: HashMap<String, Vec<String>>,
}

/// Where the selection goes when the list is shown anew.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Keep {
    /// On the message it was on, or the nearest one left.
    Place,

    /// To the first row.
    Top,
}

/// What stays in view as the list changes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum InView {
    /// The selection.
    #[default]
    Selection,

    /// The rows scrolled to by themselves; the selection may be out of view.
    Rows,
}

/// How subjects are shown.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Subjects {
    /// Notification subjects taken apart into project, result and number.
    #[default]
    Tidy,

    /// As they were sent.
    AsSent,
}

/// What the list is waiting for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Loading {
    /// Nothing.
    #[default]
    Idle,

    /// The first page, the list empty until it arrives.
    FirstPage,

    /// More of what is listed.
    More,
}

impl EnvelopeList {
    /// An empty list titled `title`, loading its first page.
    pub fn loading(title: String) -> Self {
        Self {
            title,
            loading: Loading::FirstPage,
            ..Self::default()
        }
    }

    /// Shows rows as the settings say.
    pub fn set_up(&mut self, settings: ListSettings) {
        self.bundles.on = settings.bundles;
        self.subjects = if settings.tidy_subjects {
            Subjects::Tidy
        } else {
            Subjects::AsSent
        };
    }

    /// The selected envelope.
    pub fn current(&self) -> Option<&Envelope> {
        self.envelopes.get(self.selected)
    }

    /// The envelope after the selected one.
    pub fn next_after(&self) -> Option<&Envelope> {
        self.envelopes.get(self.selected + 1)
    }

    /// How many envelopes are listed.
    pub fn len(&self) -> usize {
        self.envelopes.len() + self.bundles.hidden().count()
    }

    /// How many listed envelopes are unread.
    pub fn unread(&self) -> usize {
        self.envelopes
            .iter()
            .chain(self.bundles.hidden())
            .filter(|envelope| !envelope.has(Keyword::Seen))
            .count()
    }

    /// The envelopes on the `count` rows after the selected one.
    pub fn coming_up(&self, count: usize) -> &[Envelope] {
        let start = (self.selected + 1).min(self.envelopes.len());
        let end = (start + count).min(self.envelopes.len());
        &self.envelopes[start..end]
    }

    /// Whether the selection is on the first row.
    pub fn at_top(&self) -> bool {
        self.selected == 0
    }

    /// Whether the selection or the rows in view are close to the end, where the next page should
    /// load.
    pub fn near_end(&self) -> bool {
        self.selected + 6 >= self.envelopes.len()
            || (self.keeps == InView::Rows && self.shows_end())
    }

    /// Brings the selection back into view, after the rows were scrolled by themselves.
    pub fn follow(&mut self) {
        self.keeps = InView::Selection;
    }

    /// Starts on another mailbox or search titled `title`, forgetting marks and folds.
    pub fn open(&mut self, title: String, search: Option<String>) {
        self.title = title;
        self.search = search;
        self.trouble = None;
        self.marked.clear();
        self.bundles.close_all();
        self.show(Vec::new(), Keep::Top);
        self.loading = Loading::FirstPage;
    }

    /// Shows `envelopes` in place of what was listed, keeping marks still listed. Keeping its
    /// place, the selection stays on its message when that survives, else goes to the next
    /// survivor, else the previous one.
    pub fn show(&mut self, envelopes: Vec<Envelope>, keep: Keep) {
        let places = match keep {
            Keep::Place => self.places(),
            Keep::Top => Vec::new(),
        };
        let listed: HashSet<&str> = envelopes
            .iter()
            .map(|envelope| envelope.id.as_str())
            .collect();
        self.marked.retain(|id| listed.contains(id.as_str()));
        let survivor = places.into_iter().find(|id| listed.contains(id.as_str()));
        self.bundles.forget();
        self.envelopes = envelopes;
        self.selected = 0;
        if keep == Keep::Top {
            self.offset = 0;
            self.keeps = InView::Selection;
        }
        self.arrange(survivor);
    }

    /// The ids of the rows from the selected one down, then those above it, nearest first.
    fn places(&self) -> Vec<String> {
        let selected = self.selected.min(self.envelopes.len());
        let (above, below) = self.envelopes.split_at(selected);
        below
            .iter()
            .chain(above.iter().rev())
            .map(|envelope| envelope.id.clone())
            .collect()
    }

    /// Applies `edit` to every listed envelope among `ids`.
    pub fn edit(&mut self, ids: &[String], edit: impl Fn(&mut Envelope)) {
        self.envelopes
            .iter_mut()
            .chain(self.bundles.hidden_mut())
            .filter(|envelope| ids.contains(&envelope.id))
            .for_each(edit);
    }

    /// Whether every listed envelope among `ids` carries `keyword`.
    pub fn all_have(&self, ids: &[String], keyword: Keyword) -> bool {
        let mut targets = self
            .envelopes
            .iter()
            .chain(self.bundles.hidden())
            .filter(|envelope| ids.contains(&envelope.id));
        targets.all(|envelope| envelope.has(keyword))
    }

    /// Those of `ids` that making `change` to `keyword` would alter.
    pub fn without(&self, ids: &[String], keyword: Keyword, change: FlagChange) -> Vec<String> {
        let altered = |id: &&String| {
            let has = self.all_have(std::slice::from_ref(*id), keyword);
            has != (change == FlagChange::Add)
        };
        ids.iter().filter(altered).cloned().collect()
    }

    /// The ids actions act on: the marked envelopes, else the selected one.
    pub fn targets(&self) -> Vec<String> {
        if self.marked.is_empty() {
            return self
                .current()
                .map_or_default(|envelope| self.bundles.with_folded(envelope));
        }
        let marked = self
            .envelopes
            .iter()
            .filter(|envelope| self.marked.contains(&envelope.id));
        let hidden = self
            .bundles
            .hidden()
            .map(|envelope| envelope.id.clone())
            .filter(|id| self.marked.contains(id));
        marked
            .flat_map(|envelope| self.bundles.with_folded(envelope))
            .chain(hidden)
            .unique()
            .collect()
    }

    /// The listed envelopes among `ids`.
    pub fn envelopes_among(&self, ids: &[String]) -> Vec<Envelope> {
        let among = self
            .envelopes
            .iter()
            .chain(self.bundles.hidden())
            .filter(|envelope| ids.contains(&envelope.id));
        among.cloned().collect()
    }

    /// The `Message-ID`s of the messages listed.
    pub fn message_ids(&self) -> HashSet<&str> {
        let ids = self.envelopes.iter();
        ids.filter_map(|envelope| envelope.message_id.as_deref())
            .collect()
    }

    /// The id of the listed envelope with this `Message-ID`.
    pub fn id_of(&self, message_id: &str) -> Option<String> {
        let mut listed = self.envelopes.iter().chain(self.bundles.hidden());
        listed
            .find(|envelope| envelope.message_id.as_deref() == Some(message_id))
            .map(|envelope| envelope.id.clone())
    }

    /// Selects the envelope with `id`, if it is listed.
    pub fn select(&mut self, id: &str) {
        let id = self.bundles.shown_as(id.to_owned());
        if let Some(index) = self.envelopes.iter().position(|envelope| envelope.id == id) {
            self.selected = index;
        }
    }

    /// Selects the envelope with `id` itself, unfolding the bundle it is folded in.
    pub fn reveal(&mut self, id: &str) {
        self.select(id);
        if self.current().is_some_and(|current| current.id != id) {
            self.toggle_fold();
            self.select(id);
        }
    }

    /// Whether any envelope is marked.
    pub fn has_marks(&self) -> bool {
        !self.marked.is_empty()
    }

    /// Marks or unmarks the selected envelope.
    pub fn toggle_mark(&mut self) {
        let Some(id) = self.current().map(|envelope| envelope.id.clone()) else {
            return;
        };
        if !self.marked.remove(&id) {
            self.marked.insert(id);
        }
    }

    /// Marks every envelope, or clears the marks when all are marked.
    pub fn toggle_mark_all(&mut self) {
        if self.marked.len() == self.envelopes.len() {
            self.marked.clear();
        } else {
            self.mark_all();
        }
    }

    /// Marks every envelope.
    pub fn mark_all(&mut self) {
        let ids = self.envelopes.iter().map(|envelope| envelope.id.clone());
        self.marked = ids.collect();
    }

    /// Marks every envelope among `ids`.
    pub fn mark(&mut self, ids: Vec<String>) {
        self.marked.extend(ids);
    }

    /// Clears every mark.
    pub fn clear_marks(&mut self) {
        self.marked.clear();
    }

    /// Switches between the date and thread views, answering whether threads are now shown.
    pub fn toggle_threads(&mut self) -> bool {
        self.threaded = !self.threaded;
        let keep = self.current().map(|envelope| envelope.id.clone());
        self.arrange(keep);
        self.threaded
    }

    /// Switches between two-line and one-line rows, answering whether rows are now compact.
    pub fn toggle_compact(&mut self) -> bool {
        self.compact = !self.compact;
        self.compact
    }

    /// Switches between tidied subjects and subjects as sent, answering which it is now.
    pub fn toggle_subjects(&mut self) -> Subjects {
        self.subjects = match self.subjects {
            Subjects::Tidy => Subjects::AsSent,
            Subjects::AsSent => Subjects::Tidy,
        };
        self.subjects
    }

    /// Switches bundles on or off, answering whether they are now on.
    pub fn toggle_bundles(&mut self) -> bool {
        let keep = self.current().map(|envelope| envelope.id.clone());
        let on = self.bundles.toggle();
        self.arrange(keep);
        on
    }

    /// Unfolds the selected bundle, or folds the one the selection is in; `false` outside any.
    pub fn toggle_fold(&mut self) -> bool {
        let Some(current) = self.current().cloned() else {
            return false;
        };
        let Some(head) = self.bundles.toggle_fold(&current) else {
            return false;
        };
        self.arrange(Some(head));
        true
    }

    /// Puts the envelopes in display order and reselects `keep` when given.
    fn arrange(&mut self, keep: Option<String>) {
        self.bundles.unfold_into(&mut self.envelopes);
        self.envelopes
            .sort_by_key(|envelope| std::cmp::Reverse(envelope.date));
        self.depth = if self.threaded {
            threads::arrange(&mut self.envelopes)
        } else {
            self.bundles.fold(&mut self.envelopes)
        };
        let keep = keep.map(|id| self.bundles.shown_as(id));
        if let Some(index) =
            keep.and_then(|id| self.envelopes.iter().position(|envelope| envelope.id == id))
        {
            self.selected = index;
        }
    }
}

impl Navigate for EnvelopeList {
    fn navigate(&mut self, movement: Movement) -> bool {
        let before = self.selected;
        self.selected = movement.index(self.selected, self.envelopes.len());
        self.selected != before
    }
}

#[cfg(test)]
mod tests {
    use jiff::{SignedDuration, Timestamp};
    use rstest::rstest;

    use super::*;

    fn envelope(id: &str, hours_ago: i64) -> Envelope {
        let date = (Timestamp::now() - SignedDuration::from_hours(hours_ago)).to_string();
        let json = serde_json::json!({ "id": id, "date": date, "messageId": id });
        serde_json::from_value(json).expect("an envelope")
    }

    #[test]
    fn actions_target_the_marks_or_else_the_selection() {
        let mut list = EnvelopeList::default();
        list.show(vec![envelope("1", 1), envelope("2", 2)], Keep::Top);
        let unmarked = list.targets();

        list.navigate(Movement::Down);
        list.toggle_mark();
        list.navigate(Movement::Up);

        assert_eq!(
            (unmarked, list.targets()),
            (vec!["1".to_owned()], vec!["2".to_owned()])
        );
    }

    #[rstest]
    #[case::the_selection_survives(&["1", "3"], "2")]
    #[case::the_next_one_takes_its_place(&["2"], "3")]
    #[case::the_last_falls_back_to_the_previous(&["2", "3", "4"], "1")]
    fn removing_keeps_the_selection_on_a_survivor(
        #[case] removed: &[&str],
        #[case] selected: &str,
    ) {
        let mut list = EnvelopeList::default();
        let all = ["1", "2", "3", "4"].map(|id| envelope(id, id.parse().expect("hours")));
        list.show(all.to_vec(), Keep::Top);
        list.navigate(Movement::Down);

        let left = all
            .into_iter()
            .filter(|envelope| !removed.contains(&envelope.id.as_str()));
        list.show(left.collect(), Keep::Place);

        assert_eq!(
            list.current().map(|envelope| envelope.id.as_str()),
            Some(selected)
        );
    }
}
