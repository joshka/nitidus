//! Every mailbox as the app shows it: the mirrors, with changes on their way laid over them.
//!
//! This is where a listing from the backend, a change made on screen and the database meet. The
//! screen never keeps envelopes of its own; it shows what [`Boxes::visible`] answers.

use std::cmp::Reverse;
use std::collections::{HashMap, HashSet};

use anyhow::Result;
use jiff::Timestamp;

use super::{Change, EffectId, Effects, Extent, Mirror, Pass, Query, row_id};
use crate::mail::{
    Envelope, EnvelopePage, HIDDEN, Keyword, Message, MessageRef, Placed, RETURNED, Receipt,
};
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
    passes: HashMap<String, Pass>,

    /// What the backend found for the open search, when envelopes alone can't answer it.
    found: Option<Vec<Envelope>>,

    /// What the backend found in each mailbox for a search of them all.
    found_in: HashMap<String, Vec<Envelope>>,

    /// When hidden messages come back, by `Message-ID`, those that did included.
    snoozes: HashMap<String, Timestamp>,

    /// When [`Self::woken`] last looked.
    looked: Timestamp,

    /// The first thing that went wrong keeping mail, until the app takes it to show.
    trouble: Option<String>,
}

/// What a listing brought.
#[derive(Debug, Default)]
pub struct News {
    /// Messages not seen before.
    pub arrived: Vec<Envelope>,

    /// Whether the copy is known to be missing something, so the whole mailbox should be listed.
    pub incomplete: bool,

    /// Whether the screen should take up the change now, rather than with a later page.
    pub due: bool,
}

impl Boxes {
    /// The mailboxes kept in `store`, none loaded yet.
    pub fn new(store: Store) -> Self {
        let snoozes = store.snoozes();
        let mut boxes = Self {
            store,
            snoozes: HashMap::new(),
            looked: Timestamp::now(),
            mirrors: HashMap::new(),
            effects: Effects::default(),
            passes: HashMap::new(),
            found: None,
            found_in: HashMap::new(),
            trouble: None,
        };
        boxes.snoozes = boxes.settle(snoozes).unwrap_or_default();
        boxes
    }

    /// Hides messages until `until`, or shows them again; answers how each was before.
    pub fn snooze(
        &mut self,
        message_ids: &[String],
        until: Option<Timestamp>,
    ) -> Vec<(String, Option<Timestamp>)> {
        let before = message_ids
            .iter()
            .map(|id| (id.clone(), self.snoozes.get(id).copied()))
            .collect();
        let kept = if let Some(until) = until {
            let ids = message_ids.iter().cloned();
            self.snoozes.extend(ids.map(|id| (id, until)));
            self.store.snooze(message_ids, until)
        } else {
            self.snoozes.retain(|id, _| !message_ids.contains(id));
            self.store.wake(message_ids)
        };
        self.settle(kept);
        before
    }

    /// How many hidden messages came back between the last call and `now`.
    pub fn woken(&mut self, now: Timestamp) -> usize {
        let since = std::mem::replace(&mut self.looked, now);
        let woken = self
            .snoozes
            .values()
            .filter(|&&until| until > since && until <= now);
        woken.count()
    }

    /// Lays hiding over `envelopes`: one still hidden is marked so, one that is back takes the time
    /// it came back, which puts it on top.
    fn lay_snoozes(&self, envelopes: &mut [Envelope]) {
        if self.snoozes.is_empty() {
            return;
        }
        let now = Timestamp::now();
        for envelope in envelopes {
            let snoozed = envelope.message_id.as_ref();
            let Some(&until) = snoozed.and_then(|id| self.snoozes.get(id)) else {
                continue;
            };
            envelope.mark(if until > now { HIDDEN } else { RETURNED });
            envelope.date = Some(until);
        }
    }

    /// The copy of `mailbox` with everything the user did laid over it.
    fn as_seen(&self, mailbox: &str) -> Vec<Envelope> {
        let mut envelopes = self.copy(mailbox);
        self.effects.show(mailbox, &mut envelopes);
        self.lay_snoozes(&mut envelopes);
        envelopes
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
        self.lay_snoozes(&mut envelopes);
        envelopes.retain(|envelope| {
            let stays = !envelope.has_flag(HIDDEN);
            match query.filter(|_| self.found.is_none()) {
                Some(_) if stays && open == Some(envelope.id.as_str()) => true,
                Some(query) => query.matches(envelope),
                None => stays || self.found.is_some(),
            }
        });
        envelopes
    }

    /// How many messages of `mailbox` each of `queries` matches, `None` when it was never listed.
    /// One for every mailbox isn't counted.
    pub fn counts(&self, mailbox: &str, queries: &[&Query]) -> Option<Vec<Option<usize>>> {
        self.mirrors.get(mailbox)?;
        let envelopes = self.as_seen(mailbox);
        let count = |query: &&Query| {
            let matches = envelopes.iter().filter(|envelope| query.matches(envelope));
            (!query.is_everywhere()).then(|| matches.count())
        };
        Some(queries.iter().map(count).collect())
    }

    /// How many messages of `mailbox` are unread, `None` when it was never listed.
    pub fn unread(&self, mailbox: &str) -> Option<usize> {
        self.mirrors.get(mailbox)?;
        let envelopes = self.as_seen(mailbox);
        let unread = envelopes
            .iter()
            .filter(|envelope| !envelope.has(Keyword::Seen) && !envelope.has_flag(HIDDEN));
        Some(unread.count())
    }

    /// The conversation `envelope` of `mailbox` belongs to, from every copy at hand, oldest first,
    /// each message with its mailbox.
    pub fn conversation(&self, mailbox: &str, envelope: &Envelope) -> Vec<(String, Envelope)> {
        let ids = self.linked_to(envelope);
        let mut found = HashMap::new();
        for (place, other) in self.all_copies() {
            let id = other.message_id.as_deref().unwrap_or(&other.id);
            let related = links_of(other).any(|id| ids.contains(id));
            if related && (place == mailbox || !found.contains_key(id)) {
                found.insert(id, (place, other));
            }
        }
        let owned = |(place, envelope): (&str, &Envelope)| {
            let mut envelope = envelope.clone();
            self.effects.show_flags(place, &mut envelope);
            (place.to_owned(), envelope)
        };
        let mut messages: Vec<(String, Envelope)> = found.into_values().map(owned).collect();
        messages.sort_by_key(|(_, envelope)| envelope.date);
        messages
    }

    /// The names in `labels` of the mailboxes holding each of the messages `wanted` by
    /// `Message-ID`, as far as their copies go. `labels` pairs a mailbox's id with its name.
    pub fn labels(
        &self,
        labels: &[(String, String)],
        wanted: &HashSet<&str>,
    ) -> HashMap<String, Vec<String>> {
        let mut found: HashMap<String, Vec<String>> = HashMap::new();
        for (mailbox, name) in labels {
            let leaving = self.effects.leaving(mailbox);
            let envelopes = self.mirrors.get(mailbox).map(Mirror::envelopes);
            let staying = envelopes.unwrap_or_default().iter();
            for id in staying
                .filter(|envelope| !leaving.contains(envelope.id.as_str()))
                .filter_map(|envelope| envelope.message_id.as_deref())
                .filter(|id| wanted.contains(id))
            {
                found.entry(id.to_owned()).or_default().push(name.clone());
            }
        }
        found
    }

    /// The mailboxes whose copies hold each of the messages `ids`, where an id is the same in all.
    pub fn placed(&self, ids: &[String]) -> Vec<Placed> {
        let holding = |id: &String| {
            let holds = |mirror: &Mirror| mirror.envelopes().iter().any(|e| e.id == *id);
            let mirrors = self.mirrors.iter().filter(|(_, mirror)| holds(mirror));
            mirrors.map(|(mailbox, _)| mailbox.clone()).collect()
        };
        ids.iter()
            .map(|id| Placed {
                id: id.clone(),
                mailboxes: holding(id),
            })
            .collect()
    }

    /// The `Message-ID`s tied to `envelope` by what answers what, in every copy at hand.
    fn linked_to<'a>(&'a self, envelope: &'a Envelope) -> HashSet<&'a str> {
        let mut ids: HashSet<&str> = links_of(envelope).collect();
        let mut known = 0;
        while ids.len() > known {
            known = ids.len();
            for (_, other) in self.all_copies() {
                if links_of(other).any(|id| ids.contains(id)) {
                    ids.extend(links_of(other));
                }
            }
        }
        ids
    }

    /// The conversation of `envelope`, which is `place`, as the user left it; at least itself.
    pub fn conversation_of(
        &self,
        place: &MessageRef,
        envelope: &Envelope,
    ) -> Vec<(String, Envelope)> {
        let mut messages = self.conversation(&place.mailbox, envelope);
        if !messages.iter().any(|(_, message)| message.id == place.id) {
            let id = place.id.clone();
            let itself = Envelope {
                id,
                ..envelope.clone()
            };
            messages.push((place.mailbox.clone(), itself));
        }
        messages
    }

    /// Whether any message at hand is of a muted conversation.
    pub fn any_muted(&self) -> bool {
        self.effects.flags(Keyword::Muted)
            || self
                .all_copies()
                .any(|(_, envelope)| envelope.has(Keyword::Muted))
    }

    /// The first `count` messages of the copy of `mailbox`.
    pub fn newest(&self, mailbox: &str, count: usize) -> &[Envelope] {
        let envelopes = self.mirrors.get(mailbox).map(Mirror::envelopes);
        let envelopes = envelopes.unwrap_or_default();
        &envelopes[..count.min(envelopes.len())]
    }

    /// Every envelope of every copy at hand, with its mailbox.
    fn all_copies(&self) -> impl Iterator<Item = (&str, &Envelope)> {
        self.mirrors.iter().flat_map(|(place, mirror)| {
            let envelopes = mirror.envelopes().iter();
            envelopes.map(|envelope| (place.as_str(), envelope))
        })
    }

    /// Takes a fresh first page of `mailbox`, asked for with `asked`. A copy near `limit` messages
    /// is as full as it gets, and isn't said to be incomplete.
    pub fn first_page(
        &mut self,
        mailbox: &str,
        asked: Ticket,
        mut page: EnvelopePage,
        limit: usize,
    ) -> News {
        self.effects.catch_up(mailbox, asked, &mut page.envelopes);
        let changed = page.envelopes.clone();
        let extent = extent_of(&page);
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
        let lacking = !mirror.complete && held + limit / 10 < limit;
        let miscounted = mirror.complete && page.total.is_some_and(|total| total != held);
        let news = News {
            incomplete: merged.gap || lacking || miscounted,
            arrived: merged.arrived,
            due: true,
        };
        self.keep(mailbox, &changed, &merged.left);
        news
    }

    /// Starts listing the whole of `mailbox`; `false` when that is already under way.
    pub fn start_pass(&mut self, mailbox: &str) -> bool {
        if self.passes.contains_key(mailbox) {
            return false;
        }
        self.passes.insert(mailbox.to_owned(), Pass::default());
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
        underway.page(&page.envelopes);
        underway.disturbed |= !page.errors.is_empty();
        let full = underway.len() >= limit;
        let due = underway.is_due();
        let arrived = mirror.merge_later(page.envelopes).arrived;
        let goes_on = page.next_page.is_some() && !full;
        let left = if page.next_page.is_none() {
            self.end_pass(mailbox, Extent::Whole)
        } else if full {
            self.end_pass(mailbox, Extent::Part)
        } else {
            Vec::new()
        };
        self.keep(mailbox, &changed, &left);
        let news = News {
            arrived,
            incomplete: false,
            due: due || !goes_on,
        };
        (news, goes_on)
    }

    /// Ends the listing of `mailbox`, answering the ids it found gone.
    fn end_pass(&mut self, mailbox: &str, extent: Extent) -> Vec<String> {
        let Some(underway) = self.passes.remove(mailbox) else {
            return Vec::new();
        };
        let mirror = self.mirrors.entry(mailbox.to_owned()).or_default();
        mirror.finish(&underway, extent)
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

    /// Shows page `number` of what the backend found in `mailbox` for a search of them all.
    pub fn show_found_in(&mut self, mailbox: &str, number: usize, page: Vec<Envelope>) {
        let found = self.found_in.entry(mailbox.to_owned()).or_default();
        if number == 1 {
            found.clear();
        }
        found.extend(page);
    }

    /// Everything `query` finds in `mailboxes`, newest first, under row ids. A message in several
    /// of them is shown in the first. The row `open` stays even once it no longer matches.
    pub fn everywhere(
        &self,
        mailboxes: &[String],
        query: &Query,
        open: Option<&str>,
    ) -> Vec<Envelope> {
        let mut seen: HashSet<String> = HashSet::new();
        let mut rows = Vec::new();
        for mailbox in mailboxes {
            let mut found = self.found_in.get(mailbox).cloned().unwrap_or_default();
            self.effects.show(mailbox, &mut found);
            self.lay_snoozes(&mut found);
            let kept = self.as_seen(mailbox).into_iter().filter(|envelope| {
                let stays = open == Some(row_id(mailbox, &envelope.id).as_str());
                query.matches(envelope) || (stays && !envelope.has_flag(HIDDEN))
            });
            for mut envelope in kept.chain(found) {
                let row = row_id(mailbox, &envelope.id);
                let known = envelope.message_id.clone().unwrap_or_else(|| row.clone());
                if seen.insert(known) {
                    envelope.id = row;
                    rows.push(envelope);
                }
            }
        }
        rows.sort_by_key(|envelope| Reverse(envelope.date));
        rows
    }

    /// Forgets what a search found.
    pub fn close_search(&mut self) {
        self.found = None;
        self.found_in.clear();
    }

    /// Whether the backend's results are shown.
    pub fn shows_found(&self) -> bool {
        self.found.is_some()
    }

    /// Records a change just made on screen.
    pub fn change(&mut self, mailbox: String, ids: Vec<String>, change: Change) -> EffectId {
        self.effects.add(mailbox, ids, change)
    }

    /// The `Message-ID`s of the messages of `mailbox` with these `ids`.
    pub fn message_ids(&self, mailbox: &str, ids: &[String]) -> Vec<String> {
        let envelopes = self.mirrors.get(mailbox).into_iter();
        envelopes
            .flat_map(Mirror::envelopes)
            .filter(|envelope| ids.contains(&envelope.id))
            .filter_map(|envelope| envelope.message_id.clone())
            .collect()
    }

    /// The ids `mailbox` gives the messages with these `Message-ID`s.
    pub fn ids_of(&mut self, mailbox: &str, message_ids: &[String]) -> Vec<String> {
        self.load(mailbox);
        let known = |id: &Option<String>| id.as_ref().is_some_and(|id| message_ids.contains(id));
        let envelopes = self.mirrors.get(mailbox).into_iter();
        envelopes
            .flat_map(Mirror::envelopes)
            .filter(|envelope| known(&envelope.message_id))
            .map(|envelope| envelope.id.clone())
            .collect()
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

/// Whether a first page is the whole mailbox.
fn extent_of(page: &EnvelopePage) -> Extent {
    if page.next_page.is_some() {
        Extent::Part
    } else {
        Extent::Whole
    }
}

/// The ids tying a message to its conversation: its own and those it answers.
fn links_of(envelope: &Envelope) -> impl Iterator<Item = &str> {
    let answers = envelope.in_reply_to.iter().map(String::as_str);
    envelope.message_id.as_deref().into_iter().chain(answers)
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
        boxes.first_page(
            "INBOX",
            Ticket::default(),
            page(&["3", "2", "1"], None),
            100,
        );
        boxes
    }

    #[test]
    fn a_listing_from_before_a_move_does_not_bring_the_message_back() {
        let mut boxes = boxes();
        let asked = Ticket::default().next();
        let moved = boxes.change("INBOX".into(), vec!["2".into()], Change::Leave);
        boxes.confirm(moved, asked, &Receipt::default());

        boxes.first_page("INBOX", asked, page(&["3", "2", "1"], None), 100);

        assert_eq!(shown(&boxes), ["3", "1"]);
    }

    #[test]
    fn a_message_is_labeled_by_the_copies_it_has_not_left() {
        let mut boxes = boxes();
        let labels = [("INBOX".to_owned(), "Work".to_owned())];
        let ids = |boxes: &Boxes, wanted: &[&str]| {
            let wanted = boxes
                .copy("INBOX")
                .into_iter()
                .filter(|envelope| wanted.contains(&envelope.id.as_str()))
                .filter_map(|envelope| envelope.message_id)
                .collect::<Vec<_>>();
            let wanted = wanted.iter().map(String::as_str).collect();
            boxes.labels(&labels, &wanted).len()
        };

        let before = ids(&boxes, &["1", "2"]);
        boxes.change("INBOX".into(), vec!["2".into()], Change::Leave);

        assert_eq!((before, ids(&boxes, &["1", "2"])), (2, 1));
    }

    #[test]
    fn a_conversation_is_gathered_across_mailboxes() {
        let mut boxes = Boxes::new(Store::in_memory("demo").expect("a store"));
        let reply = |id: &str, to: &str, day| Envelope {
            in_reply_to: vec![to.to_owned()],
            ..envelope(id, "Ada", "Re: Engine", day, &[])
        };
        let whole = |envelopes| EnvelopePage {
            envelopes,
            ..page(&[], None)
        };
        let first = envelope("a", "Ada", "Engine", 1, &[]);
        let last = reply("c", "b", 3);
        let inbox = vec![last.clone(), envelope("z", "Ada", "Other", 2, &[]), first];
        boxes.first_page("INBOX", Ticket::default(), whole(inbox), 100);
        boxes.first_page(
            "Sent",
            Ticket::default(),
            whole(vec![reply("b", "a", 2)]),
            100,
        );

        let conversation = boxes.conversation("INBOX", &last);

        let places: Vec<(&str, &str)> = conversation
            .iter()
            .map(|(place, envelope)| (place.as_str(), envelope.id.as_str()))
            .collect();
        assert_eq!(places, [("INBOX", "a"), ("Sent", "b"), ("INBOX", "c")]);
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

        let news = boxes.first_page("INBOX", Ticket::default(), first, 100);

        assert!(news.incomplete, "3 are kept, but the backend says 2");
    }

    #[test]
    fn a_mailbox_beyond_the_limit_is_listed_once() {
        let mut boxes = Boxes::new(Store::in_memory("demo").expect("a store"));
        let ticket = Ticket::default();
        let first = || page(&["5", "4"], Some("2"));

        let before = boxes.first_page("INBOX", ticket, first(), 4);
        boxes.start_pass("INBOX");
        boxes.pass_page("INBOX", ticket, first(), 4);
        boxes.pass_page("INBOX", ticket, page(&["3", "2"], Some("3")), 4);
        let after = boxes.first_page("INBOX", ticket, first(), 4);

        assert!(before.incomplete && !after.incomplete);
        assert!(
            !boxes.is_complete("INBOX"),
            "searches still ask the backend"
        );
    }

    #[test]
    fn a_long_listing_is_shown_each_time_it_doubles_and_at_its_end() {
        let mut boxes = Boxes::new(Store::in_memory("demo").expect("a store"));
        boxes.start_pass("INBOX");

        let due: Vec<bool> = (1..=7)
            .map(|number| {
                let id = number.to_string();
                let page = page(&[id.as_str()], (number < 7).then_some("next"));
                boxes.pass_page("INBOX", Ticket::default(), page, 100).0.due
            })
            .collect();

        assert_eq!(due, [true, true, false, true, false, false, true]);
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
