//! The mouse: a click selects what is under it, the wheel moves through the pane it is over.

use ratatui::crossterm::event::{MouseButton, MouseEvent, MouseEventKind};
use ratatui::layout::{Position, Rect};

use super::App;
use super::navigation::Focus;
use crate::ui::movement::{Movement, Navigate};

/// Lines of a message one notch of the wheel scrolls.
const WHEEL_LINES: usize = 3;

/// Where each pane was last drawn, empty while it isn't.
#[derive(Clone, Copy, Debug, Default)]
pub struct Panes {
    /// The sidebar.
    pub sidebar: Rect,

    /// The list.
    pub list: Rect,

    /// The reader.
    pub reader: Rect,
}

impl Panes {
    /// The pane at `position`.
    fn at(self, position: Position) -> Option<Focus> {
        let panes = [
            (self.sidebar, Focus::Sidebar),
            (self.list, Focus::List),
            (self.reader, Focus::Reader),
        ];
        let mut under = panes
            .into_iter()
            .filter(|(area, _)| area.contains(position));
        under.next().map(|(_, pane)| pane)
    }
}

impl App {
    /// A click or a turn of the wheel. An open panel takes keys only.
    pub(super) fn on_mouse(&mut self, event: MouseEvent) {
        if self.overlay.is_some() {
            return;
        }
        let position = Position::new(event.column, event.row);
        match event.kind {
            MouseEventKind::Down(MouseButton::Left) => self.click(position),
            MouseEventKind::ScrollDown => self.wheel(position, Movement::Down),
            MouseEventKind::ScrollUp => self.wheel(position, Movement::Up),
            MouseEventKind::Down(MouseButton::Right | MouseButton::Middle)
            | MouseEventKind::Up(_)
            | MouseEventKind::Drag(_)
            | MouseEventKind::Moved
            | MouseEventKind::ScrollLeft
            | MouseEventKind::ScrollRight => {}
        }
    }

    /// Focuses the pane clicked, and opens the mailbox or message under the pointer.
    fn click(&mut self, position: Position) {
        let Some(pane) = self.panes.at(position) else {
            return;
        };
        self.set_focus(pane);
        match pane {
            Focus::Sidebar if self.sidebar.click(position.y - self.panes.sidebar.y) => {
                self.open_mailbox();
            }
            Focus::List if self.list.click(position.y - self.panes.list.y) => self.open_current(),
            Focus::Sidebar | Focus::List | Focus::Reader => {}
        }
    }

    /// Moves through the pane under the pointer, wherever the focus is.
    fn wheel(&mut self, position: Position, movement: Movement) {
        if self.drafting.navigate(movement) {
            return;
        }
        match self.panes.at(position) {
            Some(Focus::List) if self.list.navigate(movement) => self.open_current(),
            Some(Focus::Reader) => {
                for _ in 0..WHEEL_LINES {
                    self.reader.navigate(movement);
                }
            }
            Some(Focus::Sidebar | Focus::List) | None => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;
    use ratatui::crossterm::event::KeyModifiers;

    use super::super::tests::{app, settle};
    use super::*;
    use crate::mail::Role;

    /// The app drawn once, so its panes have places.
    fn drawn() -> (tempfile::TempDir, App) {
        let (dir, mut app) = app();
        let mut terminal = Terminal::new(TestBackend::new(120, 30)).expect("a test terminal");
        terminal.draw(|frame| app.render(frame)).expect("a frame");
        (dir, app)
    }

    /// A mouse event at `column`, `row`.
    fn mouse(app: &mut App, kind: MouseEventKind, column: u16, row: u16) {
        app.on_mouse(MouseEvent {
            kind,
            column,
            row,
            modifiers: KeyModifiers::NONE,
        });
        settle(app);
    }

    #[test]
    fn a_click_opens_the_message_under_it() {
        let (_dir, mut app) = drawn();
        let second = app.list.coming_up(1)[0].id.clone();

        // A date band, the first message, then the second.
        mouse(&mut app, MouseEventKind::Down(MouseButton::Left), 40, 4);

        assert_eq!(app.list.current().map(|e| e.id.clone()), Some(second));
    }

    #[test]
    fn a_click_opens_the_mailbox_under_it() {
        let (_dir, mut app) = drawn();

        mouse(&mut app, MouseEventKind::Down(MouseButton::Left), 5, 5);

        assert_eq!(
            (app.focus, app.in_role(Role::Drafts)),
            (Focus::Sidebar, true)
        );
    }

    #[test]
    fn the_wheel_moves_the_pane_under_the_pointer_and_leaves_the_focus() {
        let (_dir, mut app) = drawn();

        mouse(&mut app, MouseEventKind::ScrollDown, 40, 5);
        let moved = !app.list.at_top();
        mouse(&mut app, MouseEventKind::ScrollDown, 40, 25);

        assert_eq!((moved, app.focus), (true, Focus::List));
    }
}
