//! What the app knows about mail without asking the backend: a copy of each mailbox's listing, the
//! changes still on their way, searches over that copy, and the database keeping it between runs.

mod boxes;
mod effects;
mod mirror;
mod query;
mod rows;
mod rule;

pub use self::boxes::Boxes;
pub use self::effects::{Change, EffectId, Effects};
pub use self::mirror::{Extent, Mirror, Pass};
pub use self::query::{EVERYWHERE, Query};
pub use self::rows::{row_id, row_parts};
pub use self::rule::{Deed, Rule, deeds_for};
