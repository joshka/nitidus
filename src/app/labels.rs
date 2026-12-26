//! Labels: on a JMAP account a message can be in several mailboxes, each of which labels it. Which
//! ones is asked when labeling, since the copies hold only the newest of each mailbox. Without a
//! connection the copies have to do.

use ratatui::crossterm::event::KeyEvent;

use super::outbox::Undo;
use super::overlay::Overlay;
use super::triage::plural;
use super::{App, Awaiting};
use crate::mail::{FlagChange, Labeling, Mailbox, Placed, Role, Selection};
use crate::model::Change;
use crate::store::Errand;
use crate::ui::overlay::{Outcome, Picker};
use crate::worker::Request;

impl App {
    /// Asks which labels the selection has, to pick one to add or take off.
    pub(super) fn ask_for_labels(&mut self) {
        let selections = self.selections_of(&self.list.targets());
        let ids: Vec<String> = selections.into_iter().flat_map(|from| from.ids).collect();
        if !ids.is_empty() {
            let ticket = self.track("Reading labels", Request::Labels(ids.clone()));
            self.awaiting.insert(ticket, Awaiting::Labels(ids));
        }
    }

    /// There is no connection to ask: go by the copies, and the labelings still waiting.
    pub(super) fn pick_label_offline(&mut self, ids: &[String]) {
        let mut placed = self.boxes.placed(ids);
        for labeling in self.outbox.labelings() {
            for message in &mut placed {
                message.take_in(labeling);
            }
        }
        self.pick_label(placed);
    }

    /// The labels arrived: list every mailbox that can be one, those all the messages have ticked.
    pub(super) fn pick_label(&mut self, placed: Vec<Placed>) {
        if self.overlay.is_some() || placed.is_empty() {
            return;
        }
        let can_label = |mailbox: &&Mailbox| {
            matches!(mailbox.role(), Role::Inbox | Role::Archive | Role::Other)
        };
        let mailboxes = self.sidebar.mailboxes().iter().filter(can_label);
        let items = mailboxes
            .map(|mailbox| {
                let everywhere = placed.iter().all(|message| message.is_in(&mailbox.id));
                let tick = if everywhere { "✓ " } else { "  " };
                (format!("{tick}{}", mailbox.label()), mailbox.id.clone())
            })
            .collect();
        let count = placed.len();
        let title = format!("Label {count} message{}", plural(count));
        self.overlay = Some(Overlay::Labels(Picker::new(title, items), placed));
    }

    /// A key for the label picker.
    pub(super) fn on_label_key(
        &mut self,
        mut picker: Picker<String>,
        placed: Vec<Placed>,
        key: KeyEvent,
    ) {
        match picker.handle(key) {
            Outcome::Open => self.overlay = Some(Overlay::Labels(picker, placed)),
            Outcome::Cancelled => {}
            Outcome::Done(label) => self.toggle_label(&label, &placed),
        }
    }

    /// Takes `label` off the messages when all have it, else puts it on those that don't.
    fn toggle_label(&mut self, label: &str, placed: &[Placed]) {
        let labeling = toggled(label, placed);
        let name = self.sidebar.label_of(label);
        let count = labeling.selection.ids.len();
        if count == 0 {
            self.error(format!(
                "It is only in {name}: archive, move or delete it instead"
            ));
            return;
        }
        let said = match labeling.change {
            FlagChange::Add => format!("Labeled {name}:"),
            FlagChange::Remove => format!("Took {name} off"),
        };
        self.outbox.remember(Undo::Label(labeling.reversed()));
        self.send_labeling(labeling);
        self.list.clear_marks();
        self.show_list();
        self.info(format!(
            "{said} {count} message{} · u to undo",
            plural(count)
        ));
    }

    /// Reverses a labeling.
    pub(super) fn reverse_labeling(&mut self, labeling: Labeling) {
        let name = self.sidebar.label_of(&labeling.selection.mailbox);
        self.info(match labeling.change {
            FlagChange::Add => format!("Labeled {name} again"),
            FlagChange::Remove => format!("Took {name} off again"),
        });
        self.send_labeling(labeling);
        self.show_list();
    }

    /// Makes a labeling: a label taken off leaves its mailbox at once.
    pub(super) fn send_labeling(&mut self, labeling: Labeling) {
        let Selection { mailbox, ids } = labeling.selection.clone();
        let effect = (labeling.change == FlagChange::Remove)
            .then(|| self.boxes.change(mailbox, ids, Change::Leave));
        self.add_errand(Errand::Label(labeling), effect, jiff::Timestamp::now());
        self.send_due();
    }

    /// Lists the newest messages of a mailbox used as a label, for the rows to show it. One never
    /// opened may have no copy yet.
    pub(super) fn see_label(&mut self, label: String) {
        if self.boxes.load(&label) {
            self.check_mailbox(label);
        } else {
            self.look_at(label);
        }
    }

    /// The mailboxes to name on rows: those without a role, but the open one.
    pub(super) fn label_names(&self) -> Vec<(String, String)> {
        let open = self.mailbox();
        let everywhere = self.is_everywhere();
        let mailboxes = self.sidebar.mailboxes().iter();
        mailboxes
            .filter(|mailbox| mailbox.role() == Role::Other)
            .filter(|mailbox| everywhere || mailbox.id != open)
            .map(|mailbox| (mailbox.id.clone(), mailbox.label().to_owned()))
            .collect()
    }
}

/// What picking `label` does to the messages. One in no other mailbox keeps it: a message must be
/// somewhere.
fn toggled(label: &str, placed: &[Placed]) -> Labeling {
    let all_have = placed.iter().all(|message| message.is_in(label));
    let changing = placed.iter().filter(|message| {
        if all_have {
            message.mailboxes.len() > 1
        } else {
            !message.is_in(label)
        }
    });
    Labeling {
        selection: Selection {
            mailbox: label.to_owned(),
            ids: changing.map(|message| message.id.clone()).collect(),
        },
        change: if all_have {
            FlagChange::Remove
        } else {
            FlagChange::Add
        },
    }
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::super::notice::Notice;
    use super::super::tests::{app, press};
    use super::*;
    use crate::ui::status::Status;

    /// A message `id` in `mailboxes`.
    fn placed(id: &str, mailboxes: &[&str]) -> Placed {
        Placed {
            id: id.into(),
            mailboxes: mailboxes.iter().map(|&id| id.into()).collect(),
        }
    }

    #[rstest]
    #[case::none_has_it(&[placed("1", &["I"]), placed("2", &["I"])], FlagChange::Add, &["1", "2"])]
    #[case::one_lacks_it(&[placed("1", &["I", "W"]), placed("2", &["I"])], FlagChange::Add, &["2"])]
    #[case::all_have_it(&[placed("1", &["I", "W"]), placed("2", &["W", "I"])], FlagChange::Remove, &["1", "2"])]
    #[case::one_has_no_other(&[placed("1", &["W"]), placed("2", &["W", "I"])], FlagChange::Remove, &["2"])]
    fn picking_a_label_adds_it_where_it_lacks_else_removes_it(
        #[case] messages: &[Placed],
        #[case] change: FlagChange,
        #[case] ids: &[&str],
    ) {
        let labeling = toggled("W", messages);

        assert_eq!(
            (labeling.change, labeling.selection.ids),
            (change, {
                ids.iter().map(|&id| id.to_owned()).collect::<Vec<_>>()
            })
        );
    }

    #[test]
    fn without_a_connection_the_copies_and_what_waits_tell_the_labels() {
        let (_dir, mut app) = app();
        let id = app.list.current().expect("a message").id.clone();
        let (inbox, label) = (app.mailbox(), "Work".to_owned());
        app.disconnected();
        app.send_labeling(Labeling {
            selection: Selection {
                mailbox: label.clone(),
                ids: vec![id.clone()],
            },
            change: FlagChange::Add,
        });

        app.pick_label_offline(std::slice::from_ref(&id));

        let Some(Overlay::Labels(_, placed)) = &app.overlay else {
            panic!("no picker");
        };
        let mailboxes = vec![inbox, label];
        assert_eq!(placed, &[Placed { id, mailboxes }]);
    }

    #[test]
    fn an_account_without_labels_says_so() {
        let (_dir, mut app) = app();

        press(&mut app, "+");

        assert!(app.overlay.is_none());
        assert!(matches!(
            app.notice.as_ref().map(Notice::status),
            Some(Status::Error(text)) if text.contains("need a JMAP account")
        ));
    }
}
