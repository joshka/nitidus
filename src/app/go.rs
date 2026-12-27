//! Two-step keys: `g`, then where to go. A panel lists the second keys while it waits, so nothing
//! has to be remembered, and the mailboxes come from the account rather than a fixed table.

use ratatui::crossterm::event::{KeyCode, KeyEvent};

use super::App;
use super::navigation::Focus;
use super::overlay::Overlay;
use crate::mail::Role;
use crate::ui::hints::HintPanel;
use crate::ui::movement::Movement;

/// Where a second key goes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Target {
    /// The top of the focused pane.
    Top,

    /// The bottom of the focused pane.
    Bottom,

    /// The mailbox with this id.
    Mailbox(String),

    /// The view at this index.
    View(usize),

    /// What is coming up.
    Calendar,
}

/// The keys of mailboxes with a role; others are numbered.
const ROLE_KEYS: [(Role, char); 6] = [
    (Role::Inbox, 'i'),
    (Role::Drafts, 'd'),
    (Role::Sent, 's'),
    (Role::Archive, 'a'),
    (Role::Junk, 'j'),
    (Role::Trash, 't'),
];

impl App {
    /// Shows where a second key can go, and waits for it.
    pub(super) fn open_go(&mut self) {
        self.overlay = Some(Overlay::Go);
    }

    /// The second keys, what each is called, and where it goes.
    pub(super) fn go_targets(&self) -> Vec<(char, String, Target)> {
        let mut targets = vec![
            ('g', "top".to_owned(), Target::Top),
            ('e', "end".to_owned(), Target::Bottom),
        ];
        if self.has_calendars() {
            targets.push(('c', "calendar".to_owned(), Target::Calendar));
        }
        let mut number = '1'..='9';
        for mailbox in self.sidebar.mailboxes() {
            let role = ROLE_KEYS.iter().find(|&&(role, _)| {
                self.sidebar
                    .find(role)
                    .is_some_and(|first| first.id == mailbox.id)
            });
            let key = role.map(|&(_, key)| key).or_else(|| number.next());
            if let Some(key) = key {
                let target = Target::Mailbox(mailbox.id.clone());
                targets.push((key, mailbox.label().to_owned(), target));
            }
        }
        for ((index, name), key) in self.sidebar.view_names().enumerate().zip(number) {
            targets.push((key, name.to_owned(), Target::View(index)));
        }
        targets
    }

    /// The panel listing the second keys.
    pub(super) fn go_panel(&self) -> HintPanel {
        let hints = self.go_targets();
        HintPanel {
            title: "Go to",
            hints: hints
                .into_iter()
                .map(|(key, name, _)| (key, name))
                .collect(),
        }
    }

    /// Goes where the second key says; any other key only closes the panel.
    pub(super) fn on_go_key(&mut self, key: KeyEvent) {
        let KeyCode::Char(pressed) = key.code else {
            return;
        };
        let found = self
            .go_targets()
            .into_iter()
            .find(|&(key, ..)| key == pressed);
        if let Some((.., target)) = found {
            self.go_to(target);
        }
    }

    /// Goes to `target`.
    pub(super) fn go_to(&mut self, target: Target) {
        match target {
            Target::Top => self.move_focused(Movement::Top),
            Target::Bottom => self.move_focused(Movement::Bottom),
            Target::Calendar => self.open_agenda(),
            Target::Mailbox(id) => {
                self.sidebar.select_named(&id);
                self.set_focus(Focus::List);
                self.open_mailbox();
            }
            Target::View(index) => {
                self.sidebar.select_view(index);
                self.set_focus(Focus::List);
                self.open_mailbox();
            }
        }
    }
}
