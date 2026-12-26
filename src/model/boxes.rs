//! Every mailbox as the app shows it: the mirrors, with changes on their way laid over them.
//!
//! This is where a listing from the backend, a change made on screen and the database meet. The
//! screen never keeps envelopes of its own; it shows what [`Boxes::visible`] answers.

use std::collections::HashMap;

use anyhow::Result;

use super::{Change, EffectId, Effects, Extent, Mirror, Pass, Query};
use crate::mail::{Envelope, EnvelopePage, Keyword, Message, Receipt};
use crate::store::Store;
use crate::worker::Ticket;

/// The mailboxes of one account.
pub struct Boxes {
    /// What is kept between runs.
    pub store: Store,

    /// The mailboxes listed or loaded so far, by id.
    mirrors: HashMap<String, Mirror>,

    /// Changes the backend hasn't confirmed.
    effects: Effects,

    /// Listings of whole mailboxes under way, by mailbox.
    passes: HashMap<String, Underway>,

    /// What the backend found for the open search, when envelopes alone can't answer it.
    found: Option<Vec<Envelope>>,

    /// The first thing that went wrong keeping mail, until the app takes it to show.
    trouble: Option<String>,
}

/// A whole listing under way.
#[derive(Default)]
struct Underway {
    /// What has been listed.
    pass: Pass,

    /// Whether messages came or went meanwhile. Pages shift then, and one may have slipped between
    /// two, so what wasn't listed isn't taken to be gone.
    disturbed: bool,
}

/// What a listing brought.
#[derive(Debug, Default)]
pub struct News {
    /// Messages not seen before.
    pub arrived: Vec<Envelope>,

    /// Whether the copy is known to be missing something, so the whole mailbox should be listed.
    pub incomplete: bool,
}

impl Boxes {
    /// The mailboxes kept in `store`, none loaded yet.
    pub fn new(store: Store) -> Self {
        Self {
            store,
            mirrors: HashMap::new(),
            effects: Effects::default(),
            passes: HashMap::new(),
            found: None,
            trouble: None,
        }
    }

    /// Loads the copy of `mailbox` kept from before, answering whether there is one.
    pub fn load(&mut self, mailbox: &str) -> bool {
        if !self.mirrors.contains_key(mailbox) {
            let kept = self.store.listing(mailbox);
            if let Some(mirror) = self.settle(kept).flatten() {
                self.mirrors.insert(mailbox.to_owned(), mirror);
            }
        }
        self.mirrors.contains_key(mailbox)
    }

    /// Whether every message of `mailbox` is here.
    pub fn is_complete(&self, mailbox: &str) -> bool {
        self.mirrors
            .get(mailbox)
            .is_some_and(|mirror| mirror.complete)
    }

    /// What to show of `mailbox`: what the backend found for the open search, else the copy
    /// narrowed by `query`. The message with the id `open` stays even once it no longer matches, as
    /// when reading it took it out of the unread ones.
    pub fn visible(
        &self,
        mailbox: &str,
        query: Option<&Query>,
        open: Option<&str>,
    ) -> Vec<Envelope> {
        let mut envelopes = match &self.found {
            Some(found) => found.clone(),
            None => self.copy(mailbox),
        };
        self.effects.show(mailbox, &mut envelopes);
        if let Some(query) = query.filter(|_| self.found.is_none()) {
            envelopes
                .retain(|envelope| query.matches(envelope) || open == Some(envelope.id.as_str()));
        }
        envelopes
    }

    /// How many messages of `mailbox` each of `queries` matches, `None` when it was never listed.
    pub fn counts(&self, mailbox: &str, queries: &[&Query]) -> Option<Vec<usize>> {
        self.mirrors.get(mailbox)?;
        let mut envelopes = self.copy(mailbox);
        self.effects.show(mailbox, &mut envelopes);
        let count = |query: &&Query| {
            let matches = envelopes.iter().filter(|envelope| query.matches(envelope));
            matches.count()
        };
        Some(queries.iter().map(count).collect())
    }

    /// How many messages of `mailbox` are unread, `None` when it was never listed.
    pub fn unread(&self, mailbox: &str) -> Option<usize> {
        self.mirrors.get(mailbox)?;
        let mut envelopes = self.copy(mailbox);
        self.effects.show(mailbox, &mut envelopes);
        let unread = envelopes
            .iter()
            .filter(|envelope| !envelope.has(Keyword::Seen));
        Some(unread.count())
    }

    /// Takes a fresh first page of `mailbox`, asked for with `asked`.
    pub fn first_page(&mut self, mailbox: &str, asked: Ticket, mut page: EnvelopePage) -> News {
        self.effects.catch_up(mailbox, asked, &mut page.envelopes);
        let changed = page.envelopes.clone();
        let extent = if page.next_page.is_some() {
            Extent::Part
        } else {
            Extent::Whole
        };
        let mirror = self.mirrors.entry(mailbox.to_owned()).or_default();
        let merged = if page.errors.is_empty() {
            mirror.merge_first(page.envelopes, extent)
        } else {
            mirror.merge_later(page.envelopes)
        };
        if let Some(underway) = self.passes.get_mut(mailbox) {
            underway.disturbed |= !merged.arrived.is_empty() || !merged.left.is_empty();
        }

        let held = mirror.envelopes().len();
        let miscounted = mirror.complete && page.total.is_some_and(|total| total != held);
        let news = News {
            incomplete: merged.gap || !mirror.complete || miscounted,
            arrived: merged.arrived,
        };
        self.keep(mailbox, &changed, &merged.left);
        news
    }

    /// Starts listing the whole of `mailbox`; `false` when that is already under way.
    pub fn start_pass(&mut self, mailbox: &str) -> bool {
        if self.passes.contains_key(mailbox) {
            return false;
        }
        self.passes.insert(mailbox.to_owned(), Underway::default());
        true
    }

    /// Takes a page of a whole listing. The listing ends with the last page, or once it has
    /// `limit` messages; answers what arrived and whether to ask for the next page.
    pub fn pass_page(
        &mut self,
        mailbox: &str,
        asked: Ticket,
        mut page: EnvelopePage,
        limit: usize,
    ) -> (News, bool) {
        self.effects.catch_up(mailbox, asked, &mut page.envelopes);
        let changed = page.envelopes.clone();
        let mirror = self.mirrors.entry(mailbox.to_owned()).or_default();
        let underway = self.passes.entry(mailbox.to_owned()).or_default();
        underway.pass.page(&page.envelopes);
        underway.disturbed |= !page.errors.is_empty();
        let full = underway.pass.len() >= limit;
        let arrived = mirror.merge_later(page.envelopes).arrived;
        let goes_on = page.next_page.is_some() && !full;
        let left = if page.next_page.is_none() {
            self.end_pass(mailbox)
        } else {
            Vec::new()
        };
        if full {
            self.passes.remove(mailbox);
        }
        self.keep(mailbox, &changed, &left);
        let news = News {
            arrived,
            incomplete: false,
        };
        (news, goes_on)
    }

    /// Ends the listing of `mailbox`, answering the ids it found gone.
    fn end_pass(&mut self, mailbox: &str) -> Vec<String> {
        let Some(underway) = self.passes.remove(mailbox) else {
            return Vec::new();
        };
        let mirror = self.mirrors.entry(mailbox.to_owned()).or_default();
        if underway.disturbed {
            mirror.complete = true;
            Vec::new()
        } else {
            mirror.finish(&underway.pass)
        }
    }

    /// Gives up on listing `mailbox`, after a failure.
    pub fn abandon_pass(&mut self, mailbox: &str) {
        self.passes.remove(mailbox);
    }

    /// Shows page `number` of what the backend found, the first replacing earlier results.
    pub fn show_found(&mut self, number: usize, page: Vec<Envelope>) {
        let found = self.found.get_or_insert_default();
        if number == 1 {
            found.clear();
        }
        found.extend(page);
    }

    /// Forgets what a search found.
    pub fn close_search(&mut self) {
        self.found = None;
    }

    /// Whether the backend's results are shown.
    pub fn shows_found(&self) -> bool {
        self.found.is_some()
    }

    /// Records a change just made on screen.
    pub fn change(&mut self, mailbox: String, ids: Vec<String>, change: Change) -> EffectId {
        self.effects.add(mailbox, ids, change)
    }

    /// The backend made a change, all but what `receipt` names; `latest` is the last ticket given
    /// out. Answers whether everything went through.
    pub fn confirm(&mut self, id: EffectId, latest: Ticket, receipt: &Receipt) -> bool {
        let failed: Option<Vec<&str>> = receipt
            .errors
            .iter()
            .map(|error| error.id.as_deref())
            .collect();
        let Some(failed) = failed else {
            self.effects.forget(id);
            return false;
        };
        if let Some((mailbox, ids, change)) = self.effects.confirm(id, latest, &failed) {
            self.make(&mailbox, &ids, change);
        }
        receipt.errors.is_empty()
    }

    /// Makes a confirmed change in the copy for good.
    fn make(&mut self, mailbox: &str, ids: &[String], change: Change) {
        if let Some(found) = &mut self.found {
            change.apply(ids, found);
        }
        let leaves = change == Change::Leave;
        if let Some(underway) = self.passes.get_mut(mailbox).filter(|_| leaves) {
            underway.disturbed = true;
        }
        let Some(mirror) = self.mirrors.get_mut(mailbox) else {
            return;
        };
        mirror.update(|envelopes| change.apply(ids, envelopes));
        let changed: Vec<Envelope> = mirror
            .envelopes()
            .iter()
            .filter(|envelope| ids.contains(&envelope.id))
            .cloned()
            .collect();
        let left = if leaves { ids } else { &[] };
        self.keep(mailbox, &changed, left);
    }

    /// Forgets a change that was taken back or refused.
    pub fn forget(&mut self, id: EffectId) {
        self.effects.forget(id);
    }

    /// Drops what no request still unanswered, the oldest being `oldest`, can need.
    pub fn prune(&mut self, oldest: Option<Ticket>) {
        self.effects.prune(oldest);
    }

    /// The message `envelope` stands for, when it was read before.
    pub fn message(&mut self, envelope: &Envelope) -> Option<Message> {
        let kept = self.store.message(envelope.message_id.as_deref()?);
        let mut message = self.settle(kept).flatten()?;
        message.id.clone_from(&envelope.id);
        Some(message)
    }

    /// Whether `envelope`'s message is worth fetching ahead: it could be kept, and isn't yet.
    pub fn lacks_message(&mut self, envelope: &Envelope) -> bool {
        let Some(message_id) = &envelope.message_id else {
            return false;
        };
        let kept = self.store.has_message(message_id);
        self.settle(kept) == Some(false)
    }

    /// Keeps a message just read.
    pub fn keep_message(&mut self, message: &Message) {
        let kept = self.store.keep_message(message);
        self.settle(kept);
    }

    /// What went wrong with the database since last asked. Mail still works without it.
    pub fn take_trouble(&mut self) -> Option<String> {
        self.trouble.take()
    }

    /// The value of a database operation, noting its trouble when it failed.
    pub fn settle<T>(&mut self, result: Result<T>) -> Option<T> {
        result
            .map_err(|error| {
                self.trouble
                    .get_or_insert_with(|| format!("{error:#}"))
                    .clone()
            })
            .ok()
    }

    /// Everything the copy of `mailbox` holds.
    fn copy(&self, mailbox: &str) -> Vec<Envelope> {
        self.mirrors
            .get(mailbox)
            .map_or_default(|mirror| mirror.envelopes().to_vec())
    }

    /// Writes the copy of `mailbox` down.
    fn keep(&mut self, mailbox: &str, changed: &[Envelope], left: &[String]) {
        let Some(mirror) = self.mirrors.get(mailbox) else {
            return;
        };
        let kept = self.store.keep_listing(mailbox, mirror, changed, left);
        self.settle(kept);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mail::fixtures::envelope;

    /// A page of messages with these ids; `more` says whether another follows.
    fn page(ids: &[&str], more: Option<&str>) -> EnvelopePage {
        EnvelopePage {
            envelopes: ids
                .iter()
                .map(|id| envelope(id, "Ada", id, 1, &[]))
                .collect(),
            next_page: more.map(str::to_owned),
            total: None,
            errors: Vec::new(),
        }
    }

    /// The ids shown of the inbox.
    fn shown(boxes: &Boxes) -> Vec<String> {
        let visible = boxes.visible("INBOX", None, None);
        visible.into_iter().map(|envelope| envelope.id).collect()
    }

    /// An inbox holding messages 1 to 3.
    fn boxes() -> Boxes {
        let mut boxes = Boxes::new(Store::in_memory("demo").expect("a store"));
        boxes.first_page("INBOX", Ticket::default(), page(&["3", "2", "1"], None));
        boxes
    }

    #[test]
    fn a_listing_from_before_a_move_does_not_bring_the_message_back() {
        let mut boxes = boxes();
        let asked = Ticket::default().next();
        let moved = boxes.change("INBOX".into(), vec!["2".into()], Change::Leave);
        boxes.confirm(moved, asked, &Receipt::default());

        boxes.first_page("INBOX", asked, page(&["3", "2", "1"], None));

        assert_eq!(shown(&boxes), ["3", "1"]);
    }

    #[test]
    fn a_refused_change_shows_the_message_again() {
        let mut boxes = boxes();
        let moved = boxes.change("INBOX".into(), vec!["2".into()], Change::Leave);
        let hidden = shown(&boxes);

        boxes.forget(moved);

        assert_eq!((hidden.len(), shown(&boxes).len()), (2, 3));
    }

    #[test]
    fn a_total_that_does_not_add_up_asks_for_the_whole_mailbox() {
        let mut boxes = boxes();
        let first = EnvelopePage {
            total: Some(2),
            ..page(&["3", "2"], Some("2"))
        };

        let news = boxes.first_page("INBOX", Ticket::default(), first);

        assert!(news.incomplete, "3 are kept, but the backend says 2");
    }

    #[test]
    fn a_message_that_slipped_between_pages_is_not_taken_to_be_gone() {
        let mut boxes = boxes();
        let ticket = Ticket::default();
        boxes.start_pass("INBOX");
        boxes.pass_page("INBOX", ticket, page(&["3"], Some("2")), 100);
        let moved = boxes.change("INBOX".into(), vec!["3".into()], Change::Leave);
        boxes.confirm(moved, ticket, &Receipt::default());

        boxes.pass_page("INBOX", ticket, page(&["1"], None), 100);

        assert_eq!(shown(&boxes), ["2", "1"]);
    }

    #[test]
    fn a_long_mailbox_stops_at_the_limit_and_stays_incomplete() {
        let mut boxes = Boxes::new(Store::in_memory("demo").expect("a store"));
        boxes.start_pass("INBOX");

        let (_, goes_on) =
            boxes.pass_page("INBOX", Ticket::default(), page(&["3", "2"], Some("2")), 2);

        assert_eq!(
            (
                goes_on,
                boxes.is_complete("INBOX"),
                boxes.start_pass("INBOX")
            ),
            (false, false, true)
        );
    }
}
