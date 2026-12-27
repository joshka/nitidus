//! Tasks, as the calendars that hold them keep them.

use jiff::Timestamp;
use jiff::civil::Date;
use serde::{Deserialize, Serialize};

use crate::mail::When;

/// Something to do. One that repeats is listed for the time it is to be done next, and again for
/// each time it was done today.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct Task {
    /// The id of the calendar it is in.
    pub calendar: String,

    /// What the server knows it by.
    pub id: String,

    /// The version listed, which a write is made from.
    pub etag: Option<String>,

    /// What it is called.
    pub title: String,

    /// When it is to be done by, `None` for whenever.
    pub due: Option<Due>,

    /// Which of the times it repeats this is, as its rule counts them; `None` for one that doesn't
    /// repeat.
    pub time: Option<i64>,

    /// Whether it is done, which only those done today are listed with.
    pub done: bool,
}

/// What a task is to be.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Todo {
    /// What to call it.
    pub title: String,

    /// When it is to be done by, `None` for whenever.
    pub due: Option<Due>,
}

impl Task {
    /// The task as it is, to plan a change from.
    pub fn plan(&self) -> Todo {
        Todo {
            title: self.title.clone(),
            due: self.due,
        }
    }
}

/// When a task is to be done by.
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub enum Due {
    /// Some time on this day.
    Day(Date),

    /// This moment.
    At(Timestamp),
}

impl Due {
    /// The moment to sort it by, a day by its midnight here.
    pub fn moment(self) -> Timestamp {
        match self {
            Self::Day(day) => When::Days(day, day).bounds().0,
            Self::At(moment) => moment,
        }
    }

    /// Whether it is over at `now`.
    pub fn is_over(self, now: Timestamp) -> bool {
        match self {
            Self::Day(day) => When::Days(day, day).bounds().1 <= now,
            Self::At(moment) => moment < now,
        }
    }
}
