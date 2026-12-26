//! Putting messages off: they leave the list and come back to its top when their time comes.

use jiff::Timestamp;

use super::App;
use super::outbox::Undo;
use super::triage::plural;
use crate::ui::dates;

impl App {
    /// Hides the marked or selected messages until `until`.
    pub(super) fn snooze(&mut self, until: Timestamp) {
        let envelopes = self.list.envelopes_among(&self.list.targets());
        let ids: Vec<String> = envelopes
            .iter()
            .filter_map(|envelope| envelope.message_id.clone())
            .collect();
        if ids.is_empty() {
            self.error("Can't hide a message without a Message-ID");
            return;
        }
        let before = self.boxes.snooze(&ids, Some(until));
        self.outbox.remember(Undo::Snooze(before));
        self.list.clear_marks();
        self.show_list();
        let count = ids.len();
        self.info(format!(
            "{count} message{} hidden until {} · u to undo",
            plural(count),
            dates::moment(until)
        ));
    }

    /// Brings hidden messages back now, when the list shows hidden ones.
    pub(super) fn wake_or_pick(&mut self) {
        let current = self.list.current();
        if current.is_some_and(|envelope| envelope.has_flag(crate::mail::HIDDEN)) {
            let envelopes = self.list.envelopes_among(&self.list.targets());
            let ids: Vec<String> = envelopes
                .into_iter()
                .filter_map(|envelope| envelope.message_id)
                .collect();
            let before = self.boxes.snooze(&ids, None);
            self.outbox.remember(Undo::Snooze(before));
            self.list.clear_marks();
            self.show_list();
            self.info("Back in the list");
        } else if current.is_some() {
            self.pick_when(super::when::Waits::Messages);
        }
    }

    /// Hides each message until its time or shows it, answering how they were before.
    pub(super) fn set_snoozes(
        &mut self,
        until: Vec<(String, Option<Timestamp>)>,
    ) -> Vec<(String, Option<Timestamp>)> {
        let each = until.into_iter();
        each.flat_map(|(id, until)| self.boxes.snooze(&[id], until))
            .collect()
    }

    /// Puts snoozes back as they were, answering how they were until now.
    pub(super) fn reverse_snooze(
        &mut self,
        before: Vec<(String, Option<Timestamp>)>,
    ) -> Vec<(String, Option<Timestamp>)> {
        let first = before.first().map(|(id, _)| id.clone());
        let undone = self.set_snoozes(before);
        self.show_list();
        if let Some(id) = first.and_then(|id| self.list.id_of(&id)) {
            self.list.select(&id);
            self.open_current();
        }
        self.info("Put back as it was");
        undone
    }

    /// Shows the messages whose time has come since last asked.
    pub(super) fn show_woken(&mut self) {
        let woken = self.boxes.woken(Timestamp::now());
        if woken > 0 {
            self.show_list();
            self.info(format!("{woken} message{} back", plural(woken)));
        }
    }
}

#[cfg(test)]
mod tests {
    use jiff::SignedDuration;

    use super::super::tests::{app, press};
    use super::*;

    /// The selected message's `Message-ID`.
    fn selected(app: &App) -> Option<String> {
        app.list.current().and_then(|e| e.message_id.clone())
    }

    #[test]
    fn a_hidden_message_waits_in_the_later_view_and_undo_shows_it() {
        let (_dir, mut app) = app();
        let (before, first) = (app.list.len(), selected(&app));

        app.snooze(Timestamp::now() + SignedDuration::from_hours(3));
        let hidden = app.list.len();
        app.sidebar.select_view(0);
        app.open_mailbox();
        let later = (app.list.len(), selected(&app));
        app.sidebar.close_view();
        app.open_mailbox();
        press(&mut app, "u");

        assert_eq!((hidden, later), (before - 1, (1, first.clone())));
        assert_eq!((app.list.len(), selected(&app)), (before, first));
    }

    #[test]
    fn a_message_whose_time_has_come_returns_to_the_top() {
        let (_dir, mut app) = app();
        press(&mut app, "jjj");
        let put_off = selected(&app);

        app.snooze(Timestamp::now() - SignedDuration::from_mins(1));
        press(&mut app, "g");
        press(&mut app, "g");

        assert_eq!(selected(&app), put_off);
    }
}
