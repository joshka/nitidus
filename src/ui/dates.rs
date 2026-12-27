//! Dates as the list and reader show them.

use jiff::fmt::rfc2822;
use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp, ZonedDateTime};

use crate::mail::When;

/// How recent a message must be for the list to show its weekday rather than its date.
const WEEKDAY_WITHIN: SignedDuration = SignedDuration::from_hours(6 * 24);

/// How old a message is, as the list's date bands group it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Section {
    /// Still to come: hidden messages, by when they return.
    Upcoming,

    /// Sent today.
    Today,

    /// Sent yesterday.
    Yesterday,

    /// Sent in the last week.
    ThisWeek,

    /// Sent in the last month.
    ThisMonth,

    /// Anything older.
    Older,

    /// No usable date.
    Undated,
}

impl Section {
    /// The section a message sent at `date` falls in.
    pub fn of(date: Option<Timestamp>) -> Self {
        let Some(date) = date else {
            return Self::Undated;
        };
        let age = ZonedDateTime::now().date() - local(date).date();
        match age.get_days() {
            ..0 => Self::Upcoming,
            0 => Self::Today,
            1 => Self::Yesterday,
            2..=6 => Self::ThisWeek,
            7..=30 => Self::ThisMonth,
            _ => Self::Older,
        }
    }

    /// The band's label.
    pub fn label(self) -> &'static str {
        match self {
            Self::Upcoming => "Coming up",
            Self::Today => "Today",
            Self::Yesterday => "Yesterday",
            Self::ThisWeek => "This week",
            Self::ThisMonth => "This month",
            Self::Older => "Older",
            Self::Undated => "Undated",
        }
    }
}

/// A list date: the time today, the weekday this week, the day this year, else the full date.
pub fn short(date: Option<Timestamp>) -> String {
    let Some(date) = date.map(local) else {
        return String::new();
    };
    let now = ZonedDateTime::now();
    let format = if date.date() == now.date() {
        "%H:%M"
    } else if now.duration_since(&date) < WEEKDAY_WITHIN {
        "%a %H:%M"
    } else if date.year() == now.year() {
        "%b %e"
    } else {
        "%Y-%m-%d"
    };
    date.strftime(format).to_string()
}

/// A header date as written (RFC 3339 or 2822) in local time, or as written when unparsable.
pub fn long(raw: &str) -> String {
    let parsed = raw
        .parse::<Timestamp>()
        .or_else(|_| rfc2822::parse(raw).map(|date| date.timestamp()));
    let format = |date| local(date).strftime("%a, %e %b %Y  %H:%M").to_string();
    parsed.map_or_else(|_| raw.to_owned(), format)
}

/// A time to come, as said when something is put off until then.
pub fn moment(when: Timestamp) -> String {
    local(when).strftime("%a %-d %b %H:%M").to_string()
}

/// When an event is, in local time, each day named once.
pub fn span(when: When) -> String {
    let day = "%a, %-d %b %Y";
    match when {
        When::Days(first, last) if first == last => format!("{}, all day", first.strftime(day)),
        When::Days(first, last) => format!("{} – {}", first.strftime(day), last.strftime(day)),
        When::Hours(start, end) => {
            let (start, end) = (local(start), local(end));
            let begins = start.strftime("%a, %-d %b %Y  %H:%M");
            if start == end {
                begins.to_string()
            } else if start.date() == end.date() {
                format!("{begins} – {}", end.strftime("%H:%M"))
            } else {
                format!("{begins} – {}", end.strftime("%a, %-d %b  %H:%M"))
            }
        }
    }
}

/// The time of day of `when`, in local time.
pub fn hours(when: When) -> String {
    match when {
        When::Days(..) => "all day".to_owned(),
        When::Hours(start, end) => {
            let time = |moment| local(moment).strftime("%H:%M").to_string();
            format!("{}–{}", time(start), time(end))
        }
    }
}

/// `date` in the system's time zone.
pub fn local(date: Timestamp) -> ZonedDateTime {
    date.to_zoned_datetime(TimeZone::system())
}

#[cfg(test)]
mod tests {
    use jiff::ToSpan;
    use rstest::rstest;

    use super::*;

    #[rstest]
    #[case::today(0, Section::Today)]
    #[case::yesterday(1, Section::Yesterday)]
    #[case::this_week(4, Section::ThisWeek)]
    #[case::this_month(20, Section::ThisMonth)]
    #[case::older(90, Section::Older)]
    fn a_date_falls_in_the_section_for_its_age(#[case] days_ago: i64, #[case] section: Section) {
        let noon = ZonedDateTime::now()
            .date()
            .at(12, 0, 0, 0)
            .to_zoned_datetime(TimeZone::system())
            .expect("noon");
        let date = (&noon - days_ago.days()).timestamp();

        assert_eq!(Section::of(Some(date)), section);
    }

    #[test]
    fn no_date_is_undated_and_shows_nothing() {
        assert_eq!(
            (Section::of(None), short(None)),
            (Section::Undated, String::new())
        );
    }

    #[test]
    fn an_old_date_shows_in_full() {
        let date = "2020-01-03T12:00:00Z".parse().expect("a date");

        assert!(
            short(Some(date)).starts_with("2020-01-0"),
            "{}",
            short(Some(date))
        );
    }

    #[rstest]
    #[case::unparsable("sometime last week", true)]
    #[case::rfc_2822("Fri, 3 Jan 2020 12:00:00 +0000", false)]
    #[case::rfc_3339("2020-01-03T12:00:00Z", false)]
    fn a_header_date_is_reformatted_unless_unparsable(#[case] raw: &str, #[case] kept: bool) {
        assert_eq!(long(raw) == raw, kept);
    }
}
