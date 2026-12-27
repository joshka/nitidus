//! The screen: components that each own their state and draw themselves.
//!
//! Panels are told apart by background tint, never borders, and every color comes from
//! [`mod@theme`]. See `docs/conventions/ui.md`.

pub mod agenda;
pub mod backdrop;
pub mod card;
pub mod composer;
pub mod dates;
pub mod envelope_list;
pub mod help;
pub mod hints;
pub mod layout;
pub mod movement;
pub mod overlay;
pub mod progress;
pub mod reader;
pub mod sidebar;
pub mod status;
pub mod subject;
#[cfg(test)]
pub mod test_support;
pub mod theme;
pub mod topbar;

pub use self::theme::theme;
