//! Events, as calendars hold them.

use jiff::Timestamp;
use jiff::civil::Date;
use serde::{Deserialize, Serialize};

use crate::mail::When;

/// One time an event happens.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct Event {
    /// The id of the calendar it is in.
    pub calendar: String,

    /// What the server knows it by; every time a repeating event happens shares it.
    pub id: String,

    /// The version listed, which a write is made from.
    pub etag: Option<String>,

    /// What it is known by everywhere, invitations included.
    pub uid: Option<String>,

    /// What it is called.
    pub title: String,

    /// When it is.
    pub when: When,

    /// Where it is.
    pub place: Option<String>,

    /// Whether it happens more than once.
    pub repeats: bool,

    /// How many people are invited. Servers write to them when it changes.
    pub guests: usize,

    /// Whether it leaves the time free, so nothing clashes with it.
    pub free: bool,
}

/// What an event is to be.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Plan {
    /// What to call it.
    pub title: String,

    /// When it is to be.
    pub when: When,

    /// Where, `None` for nowhere in particular.
    pub place: Option<String>,
}

impl Event {
    /// The event as it is, to plan a change from.
    pub fn plan(&self) -> Plan {
        Plan {
            title: self.title.clone(),
            when: self.when,
            place: self.place.clone(),
        }
    }

    /// The moment it starts, whole days at midnight here.
    pub fn starts(&self) -> Timestamp {
        self.when.bounds().0
    }

    /// The first moment after it.
    pub fn ends(&self) -> Timestamp {
        self.when.bounds().1
    }

    /// Whether it takes time that `when` needs too. Whole days are only notes on the day.
    pub fn clashes_with(&self, when: When) -> bool {
        let (When::Hours(start, end), When::Hours(from, until)) = (self.when, when) else {
            return false;
        };
        !self.free && start < until && from < end
    }

    /// Whether any of it is on `day`, here.
    pub fn is_on(&self, day: Date) -> bool {
        let (from, until) = When::Days(day, day).bounds();
        self.starts() < until && (self.ends() > from || self.starts() == from)
    }
}

#[cfg(test)]
mod tests {
    use jiff::civil::date;
    use jiff::tz::TimeZone;
    use rstest::rstest;

    use super::*;

    /// From `start` until `end` on 19 June 2020, here.
    fn hours(start: i8, end: i8) -> When {
        let at = |hour| {
            let there = date(2020, 6, 19).at(hour, 0, 0, 0);
            let there = there.to_zoned_datetime(TimeZone::system());
            there.expect("a time").timestamp()
        };
        When::Hours(at(start), at(end))
    }

    /// An event at `when`.
    fn event(when: When) -> Event {
        Event {
            calendar: "home".to_owned(),
            id: "1".to_owned(),
            etag: None,
            uid: None,
            title: "Dentist".to_owned(),
            when,
            place: None,
            repeats: false,
            guests: 0,
            free: false,
        }
    }

    #[rstest]
    #[case::the_same_time(hours(10, 11), true)]
    #[case::partly(hours(9, 12), true)]
    #[case::straight_after(hours(11, 12), false)]
    #[case::straight_before(hours(9, 10), false)]
    #[case::the_whole_day(When::Days(date(2020, 6, 19), date(2020, 6, 19)), false)]
    fn events_clash_when_they_share_time(#[case] other: When, #[case] clashes: bool) {
        assert_eq!(event(other).clashes_with(hours(10, 11)), clashes);
    }

    #[test]
    fn nothing_clashes_with_time_left_free() {
        let free = Event {
            free: true,
            ..event(hours(10, 11))
        };

        assert!(!free.clashes_with(hours(10, 11)));
    }

    #[rstest]
    #[case::hours(hours(10, 11), true)]
    #[case::days_before(When::Days(date(2020, 6, 17), date(2020, 6, 18)), false)]
    #[case::days_around(When::Days(date(2020, 6, 18), date(2020, 6, 20)), true)]
    fn an_event_is_on_every_day_it_touches(#[case] when: When, #[case] on: bool) {
        assert_eq!(event(when).is_on(date(2020, 6, 19)), on);
    }
}
