//! Muting a conversation: it leaves the inbox, and so does whatever is added to it later.
//!
//! It is noted on the messages themselves with the keyword `$muted` (RFC 9979), so other clients
//! know, and a server that acts on it files new replies before nitidus sees them. For the others
//! nitidus does so as they arrive.

use itertools::Itertools as _;

use super::App;
use super::outbox::Undo;
use super::triage::plural;
use crate::mail::{Envelope, FlagChange, FlagUpdate, Keyword, Role, Selection};

impl App {
    /// Mutes the conversations of the selection, or unmutes them when all are muted.
    pub(super) fn toggle_mute(&mut self) {
        let targets = self.list.envelopes_among(&self.list.targets());
        let conversations: Vec<Vec<(String, Envelope)>> = targets
            .iter()
            .map(|row| self.boxes.conversation_of(&self.place_of(&row.id), row))
            .collect();
        if conversations.is_empty() {
            return;
        }
        let count = conversations.len();
        let muted = conversations.iter().all(|messages| is_muted(messages));
        let messages: Vec<(String, Envelope)> = conversations.into_iter().flatten().collect();
        let (done, steps) = if muted {
            let change = FlagChange::Remove;
            ("Unmuted", self.set_on(&messages, Keyword::Muted, change))
        } else {
            ("Muted", self.mute(&messages))
        };
        self.outbox.remember(Undo::Several(steps));
        self.list.clear_marks();
        self.show_list();
        self.info(format!(
            "{done} {count} conversation{} · u to undo",
            plural(count)
        ));
    }

    /// Mutes the conversation `messages`, and archives those in the inbox. Following it as well
    /// would win, so that ends.
    fn mute(&mut self, messages: &[(String, Envelope)]) -> Vec<Undo> {
        let mut steps = self.set_on(messages, Keyword::Followed, FlagChange::Remove);
        steps.extend(self.set_on(messages, Keyword::Muted, FlagChange::Add));
        let archive = self.sidebar.find(Role::Archive).map(|a| a.id.clone());
        let inbox = self.sidebar.find(Role::Inbox).map(|inbox| inbox.id.clone());
        if let (Some(archive), Some(inbox)) = (archive, inbox) {
            let here = messages.iter().filter(|(mailbox, _)| *mailbox == inbox);
            let here: Vec<&Envelope> = here.map(|(_, envelope)| envelope).collect();
            if !here.is_empty() {
                steps.extend(self.move_by_rule(Some(&archive), "archive", &inbox, &here));
            }
        }
        steps
    }

    /// Sets or clears `keyword` on those of `messages` that aren't that way, answering how to undo
    /// it.
    fn set_on(
        &mut self,
        messages: &[(String, Envelope)],
        keyword: Keyword,
        change: FlagChange,
    ) -> Vec<Undo> {
        let changing = messages
            .iter()
            .filter(|(_, envelope)| envelope.has(keyword) != (change == FlagChange::Add))
            .map(|(mailbox, envelope)| (mailbox.clone(), envelope.id.clone()))
            .unique()
            .into_group_map();
        let mut steps = Vec::new();
        for (mailbox, ids) in changing {
            let update = FlagUpdate {
                selection: Selection { mailbox, ids },
                keyword,
                change,
            };
            steps.push(Undo::Flag(update.reversed()));
            self.send_flag(update);
        }
        steps
    }

    /// Whether `envelope`, new in `mailbox`, belongs to a muted conversation. One that is marked
    /// itself was put there by someone, and stays.
    pub(super) fn arrives_muted(&self, mailbox: &str, envelope: &Envelope) -> bool {
        !envelope.has(Keyword::Muted)
            && self.boxes.any_muted()
            && is_muted(&self.boxes.conversation(mailbox, envelope))
    }

    /// Marks new messages of muted conversations read and archives them.
    pub(super) fn file_muted(&mut self, mailbox: &str, arrived: &[&Envelope]) {
        if arrived.is_empty() {
            return;
        }
        let archive = self.sidebar.find(Role::Archive).map(|a| a.id.clone());
        let steps = [
            self.set_by_rule(Keyword::Seen, mailbox, arrived),
            self.set_by_rule(Keyword::Muted, mailbox, arrived),
            self.move_by_rule(archive.as_deref(), "archive", mailbox, arrived),
        ];
        self.outbox
            .remember(Undo::Several(steps.into_iter().flatten().collect()));
        self.show_list();
        let count = arrived.len();
        self.info(format!(
            "Archived {count} message{} of a muted conversation · u to undo",
            plural(count)
        ));
    }
}

/// Whether a conversation is muted. Following it wins (RFC 9979).
fn is_muted(messages: &[(String, Envelope)]) -> bool {
    let any = |keyword| messages.iter().any(|(_, envelope)| envelope.has(keyword));
    any(Keyword::Muted) && !any(Keyword::Followed)
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::super::tests::app;
    use super::*;
    use crate::mail::fixtures::envelope;

    #[rstest]
    #[case::no_mark(&["seen"], false)]
    #[case::muted(&["$muted"], true)]
    #[case::followed_as_well(&["$muted", "$followed"], false)]
    fn a_conversation_is_muted_by_any_message_unless_followed(
        #[case] flags: &[&str],
        #[case] muted: bool,
    ) {
        let place = "INBOX".to_owned();
        let conversation = [
            (place.clone(), envelope("1", "Ada", "Engine", 1, flags)),
            (place, envelope("2", "Rae", "Re: Engine", 2, &[])),
        ];

        assert_eq!(is_muted(&conversation), muted);
    }

    #[test]
    fn a_muted_conversation_leaves_the_inbox_and_so_does_a_reply() {
        let (_dir, mut app) = app();
        app.disconnected();
        let (inbox, before) = (app.mailbox(), app.list.len());
        let first = app.list.current().expect("a message").clone();
        let reply = Envelope {
            in_reply_to: first.message_id.iter().cloned().collect(),
            ..envelope("new", "Bo", "Re:", 9, &[])
        };
        let expected = app.arrives_muted(&inbox, &reply);

        app.toggle_mute();

        assert!(app.list.len() < before);
        assert_eq!((expected, app.arrives_muted(&inbox, &reply)), (false, true));
        app.undo();
        assert_eq!(app.list.len(), before);
        assert!(!app.arrives_muted(&inbox, &reply));
    }
}
