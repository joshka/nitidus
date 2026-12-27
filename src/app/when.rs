//! Picking a time: for a message to come back to the list, or a draft to go out.

use jiff::civil::{Date, Time, Weekday};
use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp, ToSpan, ZonedDateTime};
use ratatui::crossterm::event::KeyEvent;

use super::App;
use super::overlay::{Overlay, PromptFor};
use crate::calendar::Due;
use crate::mail::When;
use crate::ui::dates;
use crate::ui::overlay::{Outcome, Picker, Prompt};

/// The hour a day starts, for times given as a day alone.
const MORNING: i8 = 8;

/// The hour an evening starts.
const EVENING: i8 = 18;

/// The times that can be typed, by example.
const HINT: &str = "3h  tomorrow  fri 14:00  2w  2027-01-15 9:30";

/// What waits for the picked time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Waits {
    /// The selected messages, out of sight until then.
    Messages,

    /// The draft under review, sent then.
    Draft,
}

/// A time to pick, or `None` to type another.
pub type Choice = Option<Timestamp>;

impl App {
    /// Asks when what `waits` should come up.
    pub(super) fn pick_when(&mut self, waits: Waits) {
        let title = match waits {
            Waits::Messages => "Hide until…",
            Waits::Draft => "Send…",
        };
        let choices = choices(&ZonedDateTime::now())
            .into_iter()
            .map(|(name, when)| {
                let label = format!("{name:<16}{:>16}", dates::moment(when));
                (label, Some(when))
            });
        let items = choices
            .chain(std::iter::once(("Another time…".to_owned(), None)))
            .collect();
        self.overlay = Some(Overlay::When(Picker::new(title, items), waits));
    }

    /// A key for the picker of times.
    pub(super) fn on_when_key(&mut self, mut picker: Picker<Choice>, waits: Waits, key: KeyEvent) {
        match picker.handle(key) {
            Outcome::Open => self.overlay = Some(Overlay::When(picker, waits)),
            Outcome::Cancelled => {}
            Outcome::Done(Some(when)) => self.wait_until(waits, when),
            Outcome::Done(None) => self.prompt_when(waits, ""),
        }
    }

    /// Asks for a time in words, starting from `typed`.
    fn prompt_when(&mut self, waits: Waits, typed: &str) {
        let prompt = Prompt::new("When?", typed, HINT);
        self.overlay = Some(Overlay::Prompt(prompt, PromptFor::When(waits)));
    }

    /// Acts on a typed time, asking again when it can't be read.
    pub(super) fn when_typed(&mut self, waits: Waits, typed: &str) {
        if let Some(when) = parse(typed, &ZonedDateTime::now()) {
            self.wait_until(waits, when);
        } else {
            self.error(format!("Not a time to come: {typed}"));
            self.prompt_when(waits, typed);
        }
    }

    /// Puts off what `waits` until `when`.
    fn wait_until(&mut self, waits: Waits, when: Timestamp) {
        match waits {
            Waits::Messages => self.snooze(when),
            Waits::Draft => self.send_draft_at(when),
        }
    }
}

/// The times offered, soonest first.
fn choices(now: &ZonedDateTime) -> Vec<(&'static str, Timestamp)> {
    let named = [
        ("In 3 hours", "3h"),
        ("This evening", "18:00"),
        ("Tomorrow", "tomorrow"),
        ("Saturday", "sat"),
        ("Next week", "mon"),
        ("In a month", "4w"),
    ];
    let mut choices: Vec<_> = named
        .into_iter()
        .filter(|&(name, _)| name != "This evening" || now.time() < clock(EVENING, 0))
        .filter_map(|(name, text)| Some((name, parse(text, now)?)))
        .collect();
    choices.sort_by_key(|&(_, when)| when);
    choices
}

/// The time to come that `text` names, `None` when it names none: a wait (`3h`, `2d`), or a day, a
/// time, or both.
fn parse(text: &str, now: &ZonedDateTime) -> Choice {
    let text = text.trim().to_lowercase();
    let words: Vec<&str> = text.split_whitespace().collect();
    let when = match words.as_slice() {
        [word] => wait(word, now)
            .or_else(|| at(day(word, now.date())?, clock(MORNING, 0)))
            .or_else(|| next(time(word)?, now)),
        [word, hour] => at(day(word, now.date())?, time(hour)?),
        _ => None,
    };
    when.filter(|when| *when > now.timestamp())
}

/// How long an event lasts when only its start is typed.
const AN_HOUR: SignedDuration = SignedDuration::from_hours(1);

/// The time of an event that `text` names, `None` when it names none: a day or days (`fri`, `mon to
/// wed`), hours of one (`fri 12:00-13:00`), or from one time to another on a later day. Unlike
/// [`parse`], it may be over.
pub(super) fn span(text: &str, now: &ZonedDateTime) -> Option<When> {
    let text = text.trim().to_lowercase();
    let words: Vec<&str> = text.split_whitespace().collect();
    let (first, rest) = words.split_first()?;
    let when = placed(rest, day(first, now.date())?)?;
    let forward = match when {
        When::Hours(start, end) => start < end,
        When::Days(first, last) => first <= last,
    };
    forward.then_some(when)
}

/// The time that `words` name after the day `first`.
fn placed(words: &[&str], first: Date) -> Option<When> {
    let moment = |on, hour| at(on, time(hour)?);
    let when = match *words {
        [] => When::Days(first, first),
        ["to", last] => When::Days(first, day(last, first)?),
        [from, "to", last, until] => {
            let end = moment(day(last, first)?, until)?;
            When::Hours(moment(first, from)?, end)
        }
        [hours] => {
            let (from, until) = hours.split_once('-').unwrap_or((hours, ""));
            let start = moment(first, from)?;
            let end = match until {
                "" => start.checked_add(AN_HOUR).ok()?,
                _ => moment(first, until)?,
            };
            When::Hours(start, end)
        }
        _ => return None,
    };
    Some(when)
}

/// When a task is due that `text` names: a day, or a time on one. `None` when it names none.
pub(super) fn due(text: &str, now: &ZonedDateTime) -> Option<Due> {
    let text = text.to_lowercase();
    let mut words = text.split_whitespace();
    let on = day(words.next()?, now.date())?;
    let due = match words.next() {
        None => Due::Day(on),
        Some(word) => Due::At(at(on, time(word)?)?),
    };
    words.next().is_none().then_some(due)
}

/// `due` as [`due`] reads it, blank for whenever.
pub(super) fn written_due(due: Option<Due>) -> String {
    match due {
        None => String::new(),
        Some(Due::Day(day)) => day.to_string(),
        Some(Due::At(moment)) => dates::local(moment).strftime("%Y-%m-%d %H:%M").to_string(),
    }
}

/// `when` as [`span`] reads it.
pub(super) fn written(when: When) -> String {
    match when {
        When::Days(first, last) if first == last => first.to_string(),
        When::Days(first, last) => format!("{first} to {last}"),
        When::Hours(start, end) => {
            let (start, end) = (dates::local(start), dates::local(end));
            let begins = start.strftime("%Y-%m-%d %H:%M");
            if start.date() == end.date() {
                format!("{begins}-{}", end.strftime("%H:%M"))
            } else {
                format!("{begins} to {}", end.strftime("%Y-%m-%d %H:%M"))
            }
        }
    }
}

/// A wait: minutes and hours from now, or the morning some days or weeks on.
fn wait(word: &str, now: &ZonedDateTime) -> Choice {
    let (unit_at, unit) = word.char_indices().last()?;
    let count: i32 = word[..unit_at].parse().ok()?;
    let from_now = |wait: SignedDuration| now.timestamp().checked_add(wait).ok();
    let morning = |days: i32| {
        let days = SignedDuration::from_hours(i64::from(days) * 24);
        let date = now.date().checked_add(days).ok()?;
        at(date, clock(MORNING, 0))
    };
    match unit {
        'm' => from_now(SignedDuration::from_mins(count.into())),
        'h' => from_now(SignedDuration::from_hours(count.into())),
        'd' => morning(count),
        'w' => morning(count.checked_mul(7)?),
        _ => None,
    }
}

/// The day `word` names: today, tomorrow, the next weekday of that name, or a date.
fn day(word: &str, today: Date) -> Option<Date> {
    match word {
        "today" => Some(today),
        "tomorrow" | "tom" => today.tomorrow().ok(),
        _ => {
            let date = || word.parse::<Date>().ok();
            date().or_else(|| {
                let ahead = weekday(word)?.since(today.weekday());
                let ahead = if ahead == 0 { 7 } else { ahead };
                today.checked_add(ahead.days()).ok()
            })
        }
    }
}

/// The weekday `word` names, in full or by its first three letters.
fn weekday(word: &str) -> Option<Weekday> {
    let (name, weekday) = match word.get(..3)? {
        "mon" => ("monday", Weekday::Monday),
        "tue" => ("tuesday", Weekday::Tuesday),
        "wed" => ("wednesday", Weekday::Wednesday),
        "thu" => ("thursday", Weekday::Thursday),
        "fri" => ("friday", Weekday::Friday),
        "sat" => ("saturday", Weekday::Saturday),
        "sun" => ("sunday", Weekday::Sunday),
        _ => return None,
    };
    (word.len() == 3 || word == name).then_some(weekday)
}

/// The time of day `word` names: `9`, `9:30`, `9am`, `2pm`.
fn time(word: &str) -> Option<Time> {
    let (digits, noon) = if let Some(digits) = word.strip_suffix("pm") {
        (digits, 12)
    } else {
        (word.strip_suffix("am").unwrap_or(word), 0)
    };
    let (hour, minute) = digits.split_once(':').unwrap_or((digits, "0"));
    let hour: i8 = hour.parse().ok()?;
    let half_day = digits.len() < word.len();
    let hour = if half_day { hour % 12 + noon } else { hour };
    Time::new(hour, minute.parse().ok()?, 0, 0).ok()
}

/// The next time the clock says `time`.
fn next(time: Time, now: &ZonedDateTime) -> Choice {
    let today = now.date();
    at(today, time)
        .filter(|when| *when > now.timestamp())
        .or_else(|| at(today.tomorrow().ok()?, time))
}

/// A whole hour and minute, midnight when there is no such time.
fn clock(hour: i8, minute: i8) -> Time {
    Time::new(hour, minute, 0, 0).unwrap_or_default()
}

/// `time` on `date` here; the first of two where the clocks go back, and as much later where they
/// skip it.
fn at(date: Date, time: Time) -> Choice {
    let there = date.to_datetime(time).to_zoned_datetime(TimeZone::system());
    there.ok().map(|there| there.timestamp())
}

#[cfg(test)]
mod tests {
    use jiff::civil::date;
    use rstest::rstest;

    use super::*;

    /// Wednesday 17 June 2020, 12:00.
    fn now() -> ZonedDateTime {
        let noon = at(date(2020, 6, 17), clock(12, 0)).expect("a time");
        noon.to_zoned_datetime(TimeZone::system())
    }

    #[rstest]
    #[case::hours("3h", "2020-06-17 15:00")]
    #[case::days_start_in_the_morning("2d", "2020-06-19 08:00")]
    #[case::weeks("1w", "2020-06-24 08:00")]
    #[case::tomorrow("Tomorrow", "2020-06-18 08:00")]
    #[case::weekday("fri 14:00", "2020-06-19 14:00")]
    #[case::the_same_weekday_is_next_week("wednesday", "2020-06-24 08:00")]
    #[case::later_today("17:30", "2020-06-17 17:30")]
    #[case::past_times_are_tomorrows("9am", "2020-06-18 09:00")]
    #[case::noon("tomorrow 12pm", "2020-06-18 12:00")]
    #[case::date("2020-07-01 9:15", "2020-07-01 09:15")]
    fn a_time_is_read_from_words(#[case] text: &str, #[case] expected: &str) {
        let when = parse(text, &now()).expect("a time");

        let when = when.to_zoned_datetime(TimeZone::system());
        assert_eq!(when.strftime("%Y-%m-%d %H:%M").to_string(), expected);
    }

    #[rstest]
    #[case::nonsense("soonish")]
    #[case::gone_by("2020-06-01")]
    #[case::empty("")]
    #[case::accented("3é")]
    #[case::accented_day("éé")]
    #[case::half_a_weekday("wedn")]
    #[case::no_such_time("25:00")]
    #[case::huge("4000000000w")]
    fn what_is_not_a_time_to_come_is_refused(#[case] text: &str) {
        assert_eq!(parse(text, &now()), None);
    }

    #[rstest]
    #[case::a_day("fri", "2020-06-19")]
    #[case::days("mon to wed", "2020-06-22 to 2020-06-24")]
    #[case::an_hour("tomorrow 9am", "2020-06-18 09:00-10:00")]
    #[case::hours("fri 12:00-13:30", "2020-06-19 12:00-13:30")]
    #[case::overnight("fri 22:00 to sat 1:00", "2020-06-19 22:00 to 2020-06-20 01:00")]
    #[case::gone_by("2020-01-03 9:00", "2020-01-03 09:00-10:00")]
    fn an_events_time_is_read_and_written_the_same(#[case] text: &str, #[case] expected: &str) {
        let when = span(text, &now()).expect("a time");

        assert_eq!(written(when), expected);
        assert_eq!(span(expected, &now()), Some(when));
    }

    #[rstest]
    #[case::backwards("fri 13:00-12:00")]
    #[case::days_backwards("2020-06-19 to 2020-06-18")]
    #[case::no_hour("fri noonish")]
    #[case::nothing("")]
    fn what_is_no_time_for_an_event_is_refused(#[case] text: &str) {
        assert_eq!(span(text, &now()), None);
    }

    #[rstest]
    #[case::a_day("fri", Some("2020-06-19"))]
    #[case::a_time("tomorrow 5pm", Some("2020-06-18 17:00"))]
    #[case::hours("fri 12:00-13:00", None)]
    #[case::days("mon to wed", None)]
    fn a_task_is_due_a_day_or_a_time(#[case] text: &str, #[case] expected: Option<&str>) {
        let due = due(text, &now());

        let written = due.map(|due| written_due(Some(due)));
        assert_eq!(written.as_deref(), expected);
    }

    #[test]
    fn choices_run_from_soonest_to_latest() {
        let names: Vec<&str> = choices(&now()).into_iter().map(|(name, _)| name).collect();

        assert_eq!(
            names,
            [
                "In 3 hours",
                "This evening",
                "Tomorrow",
                "Saturday",
                "Next week",
                "In a month"
            ]
        );
    }
}
