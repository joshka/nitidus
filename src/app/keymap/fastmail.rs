//! Fastmail's keys, laid over nitidus's own where the two differ. A command that loses its key here
//! gets another, so nothing is only in the palette.

use ratatui::crossterm::event::KeyCode;

use super::{Binding, bind, ch, ctrl, named};
use crate::app::action::{
    Action, ComposeAction, FocusMove, General, ListAction, ReadAction, Triage,
};
use crate::ui::movement::Movement;

/// Keys that work in every pane.
pub const GLOBAL: &[Binding] = &[
    bind(&[ch('z'), ctrl('z')], Action::General(General::Undo)),
    bind(&[ch('u')], Action::General(General::Refresh)),
    bind(&[ctrl('b')], Action::General(General::ToggleBundles)),
    bind(&[ch('>'), ch('<')], Action::General(General::ToggleFold)),
    bind(&[ctrl('s')], Action::General(General::SaveView)),
];

/// Keys of the envelope list.
pub const LIST: &[Binding] = &[bind(
    &[ch('o'), named(KeyCode::Enter)],
    Action::List(ListAction::Open),
)];

/// Keys of the reader, where `j` and `k` go between messages rather than scroll.
pub const READER: &[Binding] = &[
    bind(&[ch('j')], Action::List(ListAction::NextMessage)),
    bind(&[ch('k')], Action::List(ListAction::PreviousMessage)),
    bind(&[ch('u')], Action::Focus(FocusMove::Left)),
    bind(&[ch('y'), ch(']')], Action::Triage(Triage::Archive)),
    bind(&[ch('J')], Action::Move(Movement::Down)),
    bind(&[ch('K')], Action::Move(Movement::Up)),
];

/// Keys acting on messages, from the list or the reader.
pub const MESSAGE: &[Binding] = &[
    bind(&[ch('y')], Action::Triage(Triage::Archive)),
    bind(
        &[ch('d'), ch('#'), named(KeyCode::Delete)],
        Action::Triage(Triage::Delete),
    ),
    bind(&[ch('m'), ch('v')], Action::Triage(Triage::MoveTo)),
    bind(&[ch('l')], Action::Triage(Triage::Label)),
    bind(&[ch('s')], Action::Triage(Triage::ToggleFlag)),
    bind(&[ch('I')], Action::Triage(Triage::MarkRead)),
    bind(&[ch('U')], Action::Triage(Triage::MarkUnread)),
    bind(&[ch('M')], Action::Triage(Triage::Mute)),
    bind(&[ctrl('n')], Action::Triage(Triage::MakeRule)),
    bind(&[ch('b')], Action::Triage(Triage::Later)),
    bind(&[ch('a')], Action::Compose(ComposeAction::ReplyAll)),
    bind(&[ch('f')], Action::Compose(ComposeAction::Forward)),
    bind(&[ctrl('t')], Action::Triage(Triage::ToggleSeen)),
    bind(&[ctrl('y')], Action::Triage(Triage::CopyTo)),
    bind(&[ctrl('o')], Action::Read(ReadAction::OpenAttachments)),
    bind(&[ctrl('x')], Action::Read(ReadAction::Unsubscribe)),
];
