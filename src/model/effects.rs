//! Changes made on screen that the backend has yet to confirm.
//!
//! The mirror holds what the backend last said; these are laid over it when it is shown. A listing
//! asked for before a change went through may still arrive after it, showing the mailbox as it was,
//! so a confirmed change keeps applying to such listings until none can be on its way.

use std::collections::HashSet;

use crate::mail::{Envelope, FlagChange, Keyword};
use crate::worker::Ticket;

/// The changes, oldest first.
#[derive(Debug, Default)]
pub struct Effects {
    /// The changes.
    entries: Vec<Effect>,

    /// The last id given out.
    last: EffectId,
}

/// Names a change until it is confirmed or taken back.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct EffectId(u64);

/// What a change does to a message's row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change {
    /// It leaves the mailbox.
    Leave,

    /// A keyword is set or cleared.
    Flag(Keyword, FlagChange),
}

impl Change {
    /// Makes the change to those of `envelopes` with these `ids`.
    pub fn apply(self, ids: &[String], envelopes: &mut Vec<Envelope>) {
        match self {
            Self::Leave => envelopes.retain(|envelope| !ids.contains(&envelope.id)),
            Self::Flag(keyword, change) => envelopes
                .iter_mut()
                .filter(|envelope| ids.contains(&envelope.id))
                .for_each(|envelope| envelope.apply(keyword, change)),
        }
    }
}

/// One change to some messages of a mailbox.
#[derive(Debug)]
struct Effect {
    /// Its name.
    id: EffectId,

    /// The mailbox.
    mailbox: String,

    /// The messages.
    ids: Vec<String>,

    /// What happens to them.
    change: Change,

    /// The latest ticket given out when the backend confirmed it, `None` until then.
    confirmed: Option<Ticket>,
}

impl Effects {
    /// Records a change just made on screen.
    pub fn add(&mut self, mailbox: String, ids: Vec<String>, change: Change) -> EffectId {
        self.last = EffectId(self.last.0 + 1);
        self.entries.push(Effect {
            id: self.last,
            mailbox,
            ids,
            change,
            confirmed: None,
        });
        self.last
    }

    /// The backend made the change to all but the `failed` messages; `latest` is the last ticket
    /// given out so far. Answers the mailbox, messages and change, to make in the mirror for good.
    pub fn confirm(
        &mut self,
        id: EffectId,
        latest: Ticket,
        failed: &[&str],
    ) -> Option<(String, Vec<String>, Change)> {
        let effect = self.entries.iter_mut().find(|effect| effect.id == id)?;
        effect.ids.retain(|id| !failed.contains(&id.as_str()));
        effect.confirmed = Some(latest);
        Some((effect.mailbox.clone(), effect.ids.clone(), effect.change))
    }

    /// Forgets a change that was taken back, or that the backend refused.
    pub fn forget(&mut self, id: EffectId) {
        self.entries.retain(|effect| effect.id != id);
    }

    /// Lays unconfirmed changes over `envelopes`, a copy of what `mailbox` holds.
    pub fn show(&self, mailbox: &str, envelopes: &mut Vec<Envelope>) {
        self.lay_over(mailbox, envelopes, |effect| effect.confirmed.is_none());
    }

    /// Lays the unconfirmed keyword changes over one message of `mailbox`.
    pub fn show_flags(&self, mailbox: &str, envelope: &mut Envelope) {
        let effects = self.entries.iter();
        for effect in effects.filter(|effect| effect.confirmed.is_none()) {
            if let Change::Flag(keyword, change) = effect.change
                && effect.mailbox == mailbox
                && effect.ids.contains(&envelope.id)
            {
                envelope.apply(keyword, change);
            }
        }
    }

    /// Whether an unconfirmed change sets `keyword` on anything.
    pub fn flags(&self, keyword: Keyword) -> bool {
        self.entries.iter().any(|effect| {
            effect.confirmed.is_none() && effect.change == Change::Flag(keyword, FlagChange::Add)
        })
    }

    /// The messages leaving `mailbox` that the backend has yet to confirm.
    pub fn leaving(&self, mailbox: &str) -> HashSet<&str> {
        self.entries
            .iter()
            .filter(|effect| effect.mailbox == mailbox && effect.confirmed.is_none())
            .filter(|effect| effect.change == Change::Leave)
            .flat_map(|effect| effect.ids.iter().map(String::as_str))
            .collect()
    }

    /// Brings a listing asked for with `asked` up to date with what was confirmed since.
    pub fn catch_up(&self, mailbox: &str, asked: Ticket, envelopes: &mut Vec<Envelope>) {
        self.lay_over(mailbox, envelopes, |effect| {
            effect.confirmed.is_some_and(|latest| asked <= latest)
        });
    }

    /// Forgets confirmed changes that no unanswered request, the oldest being `oldest`, predates.
    pub fn prune(&mut self, oldest: Option<Ticket>) {
        self.entries.retain(|effect| {
            effect
                .confirmed
                .is_none_or(|latest| oldest.is_some_and(|oldest| oldest <= latest))
        });
    }

    /// Makes the changes `chosen` picks in `envelopes`.
    fn lay_over(
        &self,
        mailbox: &str,
        envelopes: &mut Vec<Envelope>,
        chosen: impl Fn(&Effect) -> bool,
    ) {
        let effects = self.entries.iter();
        for effect in effects.filter(|effect| effect.mailbox == mailbox && chosen(effect)) {
            effect.change.apply(&effect.ids, envelopes);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mail::fixtures::envelope;

    /// Two messages of one mailbox.
    fn inbox() -> Vec<Envelope> {
        vec![
            envelope("1", "Ada", "One", 2, &[]),
            envelope("2", "Bo", "Two", 1, &[]),
        ]
    }

    /// How many messages show after `lay` is done to the inbox.
    fn count(lay: impl Fn(&mut Vec<Envelope>)) -> usize {
        let mut envelopes = inbox();
        lay(&mut envelopes);
        envelopes.len()
    }

    #[test]
    fn a_change_shows_until_it_is_taken_back() {
        let mut effects = Effects::default();

        let id = effects.add("INBOX".into(), vec!["1".into()], Change::Leave);
        let shown = count(|inbox| effects.show("INBOX", inbox));
        let elsewhere = count(|other| effects.show("Archive", other));
        effects.forget(id);

        assert_eq!(
            (
                shown,
                elsewhere,
                count(|inbox| effects.show("INBOX", inbox))
            ),
            (1, 2, 2)
        );
    }

    #[test]
    fn a_listing_older_than_the_confirmation_is_brought_up_to_date() {
        let mut effects = Effects::default();
        let before = Ticket::default().next();
        let after = before.next();
        let id = effects.add("INBOX".into(), vec!["1".into()], Change::Leave);
        effects.confirm(id, before, &[]);

        let stale = count(|inbox| effects.catch_up("INBOX", before, inbox));
        let fresh = count(|inbox| effects.catch_up("INBOX", after, inbox));

        assert_eq!((stale, fresh), (1, 2));
    }

    #[test]
    fn a_confirmed_change_is_kept_while_an_older_request_is_unanswered() {
        let mut effects = Effects::default();
        let asked = Ticket::default().next();
        let id = effects.add("INBOX".into(), vec!["1".into()], Change::Leave);
        effects.confirm(id, asked, &[]);

        effects.prune(Some(asked));
        let waiting = effects.entries.len();
        effects.prune(Some(asked.next()));

        assert_eq!((waiting, effects.entries.len()), (1, 0));
    }
}
