//! Who a draft goes to: asked for before a new message is written, and changed from the review
//! screen, with people the account knows offered as a name is typed.

use ratatui::crossterm::event::KeyEvent;

use super::App;
use super::overlay::Overlay;
use crate::mail::{Address, Envelope, Mailbox, Role};
use crate::store::Met;
use crate::ui::overlay::{Outcome, Recipients};

/// Which header is being filled in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Header {
    /// The `To` of a message not yet written; the editor comes next.
    First,

    /// The recipients.
    To,

    /// Those who get a copy.
    Cc,

    /// Those who get one without the others knowing.
    Bcc,
}

impl App {
    /// Asks who the open draft goes to in `header`.
    pub(super) fn ask_recipients(&mut self, header: Header) {
        let Some(composer) = self.drafting.composer() else {
            return;
        };
        let draft = &composer.draft;
        let (title, entered) = match header {
            Header::First => ("New message to…", &draft.to),
            Header::To => ("To", &draft.to),
            Header::Cc => ("Cc", &draft.cc),
            Header::Bcc => ("Bcc", &draft.bcc),
        };
        let field = Recipients::new(title, entered.clone());
        self.overlay = Some(Overlay::Recipients(field, header));
    }

    /// A key for the field. Leaving it before a new message is written drops that message.
    pub(super) fn on_recipients_key(
        &mut self,
        mut field: Recipients,
        header: Header,
        key: KeyEvent,
    ) {
        let typed = field.typed().to_owned();
        match field.handle(key) {
            Outcome::Open => {
                if field.typed() != typed {
                    field.offer(self.people(field.typed()));
                }
                self.overlay = Some(Overlay::Recipients(field, header));
            }
            Outcome::Cancelled if header == Header::First => self.discard_draft(),
            Outcome::Cancelled => {}
            Outcome::Done(addresses) => self.address(header, addresses),
        }
    }

    /// The people `typed` could mean.
    pub(super) fn people(&mut self, typed: &str) -> Vec<Address> {
        if typed.is_empty() {
            return Vec::new();
        }
        let people = self.boxes.store.people(typed);
        self.boxes.settle(people).unwrap_or_default()
    }

    /// Puts `addresses` in the draft.
    fn address(&mut self, header: Header, addresses: Vec<String>) {
        let Some(draft) = self.drafting.draft_mut() else {
            return;
        };
        match header {
            Header::First | Header::To => draft.to = addresses,
            Header::Cc => draft.cc = addresses,
            Header::Bcc => draft.bcc = addresses,
        }
        if header == Header::First {
            self.drafting.request_edit();
        }
        self.keep_draft();
    }

    /// Remembers who wrote the messages new to `mailbox`, or who they were sent to.
    pub(super) fn meet(&mut self, mailbox: &str, arrived: &[Envelope]) {
        let role = self
            .sidebar
            .mailboxes()
            .iter()
            .find(|known| known.id == mailbox)
            .map_or(Role::Other, Mailbox::role);
        let met = match role {
            Role::Junk | Role::Trash | Role::Drafts => return,
            Role::Sent => self.boxes.store.meet(
                arrived.iter().flat_map(|envelope| &envelope.to),
                Met::Written,
            ),
            Role::Inbox | Role::Archive | Role::Other => self.boxes.store.meet(
                arrived.iter().flat_map(|envelope| &envelope.from),
                Met::Heard,
            ),
        };
        self.boxes.settle(met);
    }
}

#[cfg(test)]
mod tests {
    use ratatui::crossterm::event::KeyCode;

    use super::super::tests::{app, press};
    use super::*;

    /// Presses a named key.
    fn key(app: &mut App, code: KeyCode) {
        app.on_key(KeyEvent::from(code));
    }

    #[test]
    fn a_new_message_asks_who_it_goes_to_and_completes_their_name() {
        let (_dir, mut app) = app();
        press(&mut app, "clove");

        key(&mut app, KeyCode::Enter);

        let draft = &app.drafting.composer().expect("a draft").draft;
        assert_eq!(draft.to, ["Ada Lovelace <ada@analytical.test>"]);
        assert!(app.drafting.take_edit_request(), "the editor comes next");
    }

    #[test]
    fn leaving_the_question_drops_the_message() {
        let (_dir, mut app) = app();
        press(&mut app, "c");

        key(&mut app, KeyCode::Esc);

        assert!(!app.drafting.is_open());
    }

    #[test]
    fn copies_are_added_from_the_review_screen() {
        let (_dir, mut app) = app();
        press(&mut app, "cada@x.test");
        key(&mut app, KeyCode::Enter);
        press(&mut app, "crae@x.test");

        key(&mut app, KeyCode::Enter);

        let draft = &app.drafting.composer().expect("a draft").draft;
        assert_eq!(
            (draft.to.len(), draft.cc.as_slice()),
            (1, &["rae@x.test".to_owned()][..])
        );
    }
}
