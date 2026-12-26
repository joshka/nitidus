//! The conversation in a drawer over the list, so the open message can be read beside it.

use ratatui::Frame;
use ratatui::crossterm::event::KeyEvent;
use ratatui::layout::Rect;

use super::App;
use super::action::{Action, ReadAction};
use super::overlay::Overlay;
use crate::mail::MessageRef;
use crate::ui::overlay::Outcome;
use crate::ui::reader::Drawer;

impl App {
    /// Opens the conversation of the message shown beside it.
    pub(super) fn open_drawer(&mut self) {
        if self.reader.message().is_none() {
            self.error("No message open");
            return;
        }
        let turns = self.turns();
        if turns.len() < 2 {
            self.info("The only message in its conversation");
            return;
        }
        self.overlay = Some(Overlay::Conversation(Drawer::new(turns)));
    }

    /// Shows what has arrived of the conversation in the open drawer.
    pub(super) fn refresh_drawer(&mut self) {
        if !matches!(self.overlay, Some(Overlay::Conversation(_))) {
            return;
        }
        let turns = self.turns();
        if let Some(Overlay::Conversation(drawer)) = &mut self.overlay {
            drawer.show(turns);
        }
    }

    /// A key for the drawer. The one that opened it closes it, and those that scroll the message
    /// from elsewhere still do.
    pub(super) fn on_drawer_key(&mut self, mut drawer: Drawer, key: KeyEvent) {
        let action = self.context().action(key);
        if action == Some(Action::Read(ReadAction::Drawer)) {
            return;
        }
        if let Some(Action::Read(ReadAction::Scroll(movement))) = action {
            self.reader.nudge(movement);
            self.overlay = Some(Overlay::Conversation(drawer));
            return;
        }
        match drawer.handle(key) {
            Outcome::Open => self.overlay = Some(Overlay::Conversation(drawer)),
            Outcome::Cancelled => {}
            Outcome::Done(place) => self.open_from_drawer(&place),
        }
    }

    /// Selects and opens the message at `place`, unfolding the bundle it is in; one that isn't
    /// listed here stays where it is.
    fn open_from_drawer(&mut self, place: &MessageRef) {
        let Some(id) = self.listed_as(place) else {
            let mut mailboxes = self.sidebar.mailboxes().iter();
            let mailbox = mailboxes
                .find(|mailbox| mailbox.id == place.mailbox)
                .map_or(place.mailbox.as_str(), |mailbox| mailbox.name.as_str());
            self.info(format!("Not listed here; it is in {mailbox}"));
            return;
        };
        self.list.reveal(&id);
        self.open_current();
    }

    /// The id the list knows the conversation's message at `place` by.
    fn listed_as(&self, place: &MessageRef) -> Option<String> {
        let mut conversation = self.opening.conversation().iter();
        let (_, envelope) = conversation
            .find(|(mailbox, envelope)| *mailbox == place.mailbox && envelope.id == place.id)?;
        self.list.id_of(envelope.message_id.as_deref()?)
    }

    /// Draws the open drawer over whatever leaves the message in sight: the panes before the
    /// reader, the list above it, or half of a reader shown alone.
    pub(super) fn render_drawer(&mut self, frame: &mut Frame<'_>, area: Rect) {
        let place = beside(self.panes.reader, area);
        if let Some(Overlay::Conversation(drawer)) = &mut self.overlay {
            frame.render_widget(drawer, place);
        }
    }
}

/// The narrowest half of a reader shown alone that a drawer is worth reading in.
const HALF: u16 = 45;

/// Where in `area` a drawer goes for the message in `reader`.
fn beside(reader: Rect, area: Rect) -> Rect {
    if reader.is_empty() {
        area
    } else if reader.x > area.x && reader.right() == area.right() && reader.y == area.y {
        Rect {
            width: reader.x - area.x,
            ..area
        }
    } else if reader.y > area.y && reader.width > area.width / 2 && reader.right() == area.right() {
        Rect {
            y: area.y,
            height: reader.y - area.y,
            ..reader
        }
    } else if area.width / 2 >= HALF {
        Rect {
            x: area.right() - area.width / 2,
            width: area.width / 2,
            ..area
        }
    } else {
        area
    }
}

#[cfg(test)]
mod tests {
    use ratatui::crossterm::event::{KeyCode, KeyModifiers};
    use rstest::rstest;

    use super::super::tests::{app, press, screen};
    use super::*;

    /// Presses the key that opens and closes the drawer.
    fn toggle(app: &mut App) {
        app.on_key(KeyEvent::new(KeyCode::Char('e'), KeyModifiers::CONTROL));
    }

    #[rstest]
    #[case::three_panes(Rect::new(60, 1, 60, 28), Rect::new(0, 1, 60, 28))]
    #[case::stacked(Rect::new(22, 14, 98, 15), Rect::new(22, 1, 98, 13))]
    #[case::alone(Rect::new(0, 1, 120, 28), Rect::new(60, 1, 60, 28))]
    #[case::one_by_one(Rect::new(14, 5, 92, 24), Rect::new(60, 1, 60, 28))]
    #[case::list_alone(Rect::ZERO, Rect::new(0, 1, 120, 28))]
    fn the_message_stays_in_sight(#[case] reader: Rect, #[case] drawer: Rect) {
        assert_eq!(beside(reader, Rect::new(0, 1, 120, 28)), drawer);
    }

    #[test]
    fn a_narrow_reader_alone_is_covered() {
        let area = Rect::new(0, 1, 80, 22);

        assert_eq!(beside(area, area), area);
    }

    #[test]
    fn a_message_without_a_conversation_opens_no_drawer() {
        let (_dir, mut app) = app();

        toggle(&mut app);

        assert!(app.overlay.is_none(), "{}", screen(&mut app));
    }

    #[test]
    fn the_key_that_opens_the_drawer_closes_it() {
        let mut work = super::super::opening::tests::conversation_app();

        toggle(&mut work.1);
        let open = screen(&mut work.1);
        toggle(&mut work.1);

        assert!(open.contains("Conversation   2 of 4"), "{open}");
        assert!(work.1.overlay.is_none(), "it closed");
    }

    #[test]
    fn enter_opens_the_chosen_message_unless_it_is_elsewhere() {
        let (_dir, mut app) = super::super::opening::tests::conversation_app();
        let subject = |app: &App| app.list.current().and_then(|e| e.message_id.clone());
        let before = subject(&app);

        toggle(&mut app);
        app.on_key(KeyEvent::from(KeyCode::Enter));
        let said = screen(&mut app);
        let stayed = subject(&app);
        toggle(&mut app);
        press(&mut app, "k");
        app.on_key(KeyEvent::from(KeyCode::Enter));

        assert!(said.contains("Not listed here; it is in Sent"), "{said}");
        assert_eq!(stayed, before);
        assert_eq!(subject(&app).as_deref(), Some("launch-1@nitidus.test"));
    }
}
