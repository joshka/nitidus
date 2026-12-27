//! Tasks as the iCalendar text (RFC 5545) a `CalDAV` server keeps them in.
//!
//! A repeating task is one text for all its times. Ticking one off adds the change to that one
//! time, as calendars do for an event moved on one day, and leaves the rule alone, so the rest of
//! the series stays to be done.

use anyhow::{Context, Result, bail};
use ical::component::{IcalComponent, IcalComponentKind};
use ical::prop::IcalPropKind;
use ical::recur::instant::{IcalRecurInstant, IcalRecurTimeline};
use ical::tree::cst::{IcalCst, IcalItem};
use ical::tree::line::IcalLine;
use ical::tz::IcalTz;
use ical::tzdb;
use ical::value::IcalValue;
use jiff::civil::DateTime;
use jiff::tz::TimeZone;
use jiff::{Timestamp, ZonedDateTime};

use super::object::{
    add_zone, day, drop_lines, has, is, lines, put_moments, repeats, replace, replaces, text,
    timeline, utc,
};
use super::{Due, Task, Todo, Window};
use crate::mail::event_text;
use crate::ui::dates::local;

/// The component a task is.
const TASK: &str = "VTODO";

/// The most times of one task that are gone through, so that a rule repeating every second ends.
const MOST_TIMES: usize = 20_000;

/// A year whose time zone rules do for a task without a date.
const LAST_YEAR: i16 = 2100;

/// The lines that say whether a task is done.
const PROGRESS: [&str; 3] = ["STATUS", "COMPLETED", "PERCENT-COMPLETE"];

/// The lines that belong to a whole series, not to one time of it.
const SERIES: [&str; 7] = [
    "RRULE", "RDATE", "EXDATE", "EXRULE", "DTSTART", "DUE", "DURATION",
];

/// How far a task is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Progress {
    /// Still to be done.
    Open,

    /// Done, and when that was, if it says.
    Done(Option<Timestamp>),

    /// Not to be done after all.
    Off,
}

/// The tasks in some iCalendar text.
struct Todos<'c, 'a> {
    /// The task itself and the changes to single times of it.
    parts: Vec<&'c IcalComponent<'a>>,

    /// Where the task itself is in [`Self::parts`].
    whole: usize,

    /// The time zones it names.
    zones: Vec<IcalTz>,

    /// The times it is to be done.
    timeline: IcalRecurTimeline,
}

impl<'c, 'a> Todos<'c, 'a> {
    /// The task in `parts`, whose rule is looked at until `last_year`. `None` when there is none.
    fn of(parts: &'c [IcalComponent<'a>], last_year: i16) -> Option<Self> {
        let zones = tzdb::zones(parts, last_year.into());
        let todos = parts.iter();
        let todos = todos.filter(|part| part.name == IcalComponentKind::VTodo.into());
        let todos: Vec<_> = todos.collect();
        let mut wholes = todos.iter();
        let whole = wholes.position(|part| !has(part, IcalPropKind::RecurrenceId));
        let whole = whole.unwrap_or_default();
        let timeline = timeline(parts, todos.get(whole)?, &zones);
        Some(Self {
            parts: todos,
            whole,
            zones,
            timeline,
        })
    }

    /// The part about `time` alone, by its place among the parts.
    fn own(&self, time: &IcalRecurInstant) -> Option<usize> {
        let mut parts = self.parts.iter();
        parts.position(|part| replaces(part, time, &self.zones))
    }

    /// How far the task is at `time`.
    fn progress(&self, time: &IcalRecurInstant) -> Progress {
        let part = self.own(time).unwrap_or(self.whole);
        progress(self.parts[part])
    }

    /// The task at `time`, or at no time in particular, as one to be done.
    fn task(&self, time: Option<&IcalRecurInstant>) -> Task {
        let whole = self.parts[self.whole];
        let part = time.and_then(|time| self.own(time));
        let part = part.map_or(whole, |own| self.parts[own]);
        let title = event_text(part, IcalPropKind::Summary);
        Task {
            calendar: String::new(),
            id: String::new(),
            etag: None,
            title: title.unwrap_or_else(|| "(untitled)".to_owned()),
            due: time.and_then(due),
            time: time
                .filter(|_| repeats(whole))
                .map(|time| time.id.seconds()),
            done: false,
        }
    }

    /// The times the task is listed for at `now`, until `until`: those done today, and the one to
    /// do next. That is the last one due by today, as doing it makes up for any missed before it,
    /// or else the first to come. Those before one already done are passed over.
    fn listed(&self, now: &ZonedDateTime, until: Timestamp) -> Vec<Task> {
        let mut listed = Vec::new();
        let mut next = None;
        let times = self.timeline.expand(i64::MIN, until.as_second());
        for time in times.take(MOST_TIMES) {
            let to_come = due(&time).is_some_and(|due| local(due.moment()).date() > now.date());
            if to_come && next.is_some() {
                break;
            }
            match self.progress(&time) {
                Progress::Open => next = Some(time),
                Progress::Off => {}
                Progress::Done(at) => {
                    next = None;
                    if at.is_some_and(|at| local(at).date() == now.date()) {
                        listed.push(done(self.task(Some(&time))));
                    }
                }
            }
        }
        listed.extend(next.map(|time| self.task(Some(&time))));
        listed
    }
}

/// The task in `text` as it is listed at `now`, looking ahead to the end of `window`. Its calendar
/// and what the server knows it by aren't in the text, and are left blank.
pub fn read(text: &str, window: Window, now: &ZonedDateTime) -> Vec<Task> {
    let parsed = IcalCst::parse_recovering(text);
    let Some(calendar) = parsed.calendars.first().map(IcalCst::decode) else {
        return Vec::new();
    };
    let last_year = window.until.to_zoned_datetime(TimeZone::UTC).year();
    let Some(todos) = Todos::of(&calendar.components, last_year) else {
        return Vec::new();
    };
    let whole = todos.parts[todos.whole];
    let dated = [IcalPropKind::DtStart, IcalPropKind::Due];
    let dated = dated.into_iter().any(|kind| has(whole, kind));
    let progress = progress(whole);
    let ended = progress != Progress::Open;
    match progress {
        Progress::Open | Progress::Done(_) if dated && !(ended && repeats(whole)) => {
            todos.listed(now, window.until)
        }
        Progress::Open => vec![todos.task(None)],
        Progress::Done(Some(at)) if !repeats(whole) && local(at).date() == now.date() => {
            vec![done(todos.task(None))]
        }
        Progress::Done(_) | Progress::Off => Vec::new(),
    }
}

/// `task` once it is done.
fn done(task: Task) -> Task {
    Task { done: true, ..task }
}

/// How far `part` says it is.
fn progress(part: &IcalComponent<'_>) -> Progress {
    let status = event_text(part, IcalPropKind::Status).map(|status| status.to_uppercase());
    match status.as_deref() {
        Some("COMPLETED") => Progress::Done(completed(part)),
        Some("CANCELLED") => Progress::Off,
        None if has(part, IcalPropKind::Completed) => Progress::Done(completed(part)),
        None | Some(_) => Progress::Open,
    }
}

/// When `part` was done.
fn completed(part: &IcalComponent<'_>) -> Option<Timestamp> {
    let mut props = part.props.iter();
    let prop = props.find(|prop| prop.name == IcalPropKind::Completed.into())?;
    let IcalValue::DateTime(written) = &prop.value else {
        return None;
    };
    let written = written.0.trim_end_matches('Z');
    let moment = DateTime::strptime("%Y%m%dT%H%M%S", written).ok()?;
    let moment = moment.to_zoned_datetime(TimeZone::UTC).ok()?;
    Some(moment.timestamp())
}

/// When a task is to be done by at `time`.
fn due(time: &IcalRecurInstant) -> Option<Due> {
    let moment = Timestamp::from_second(time.end).ok()?;
    if time.date {
        return Some(Due::Day(civil(moment).date()));
    }
    if !time.floating {
        return Some(Due::At(moment));
    }
    let here = civil(moment).to_zoned_datetime(TimeZone::system()).ok()?;
    Some(Due::At(here.timestamp()))
}

/// What a clock that counts from the epoch without a zone shows at `moment`.
fn civil(moment: Timestamp) -> DateTime {
    moment.to_zoned_datetime(TimeZone::UTC).datetime()
}

/// The task `held` with the time `task` is about done at `now`, or to be done again if it was done.
///
/// # Errors
///
/// Fails when `held` holds no such task.
pub fn tick(held: &str, task: &Task, now: Timestamp) -> Result<String> {
    let parsed = IcalCst::parse_recovering(held).calendars.into_iter().next();
    let mut calendar = parsed.context("no calendar to change")?.into_static();
    let place = place(&calendar, task)?;
    let mut todos = calendar.items.iter_mut().filter_map(todo);
    let part = todos.nth(place.part).context("no task to change")?;
    let Some(time) = place.alone else {
        put_progress(part, task, now)?;
        return Ok(calendar.to_string());
    };
    let mut alone = single(part, &time)?;
    put_progress(&mut alone, task, now)?;
    calendar.push_component(alone);
    Ok(calendar.to_string())
}

/// A new task as `todo` says, known as `uid` and made at `now`.
pub fn write(todo: &Todo, uid: &str, now: Timestamp) -> Result<String> {
    let mut calendar = IcalCst::v2();
    calendar.push_raw("PRODID:-//nitidus//nitidus//EN")?;
    let mut task = IcalCst::empty(TASK);
    task.push(text(IcalPropKind::Uid, uid));
    task.push_raw(&format!("DTSTAMP:{}", utc(now)))?;
    task.push(text(IcalPropKind::Summary, &todo.title));
    let zone = put_due(&mut task, todo.due)?;
    add_zone(&mut calendar, zone);
    calendar.push_component(task);
    Ok(calendar.to_string())
}

/// The task `held` with what differs between `task` and `new` made as `new` says, at `now`. A new
/// title goes for every time it repeats, but for those with a title of their own.
///
/// # Errors
///
/// Fails when `held` holds no task, and when a repeating one would move.
pub fn change(held: &str, task: &Task, new: &Todo, now: Timestamp) -> Result<String> {
    let parsed = IcalCst::parse_recovering(held).calendars.into_iter().next();
    let mut calendar = parsed.context("no calendar to change")?.into_static();
    let outline = outline(&calendar, new)?;
    let todos = calendar.items.iter_mut().filter_map(todo);
    for part in todos
        .zip(&outline.titled)
        .filter_map(|(part, titled)| titled.then_some(part))
    {
        replace(part, "DTSTAMP", &format!("DTSTAMP:{}", utc(now)))?;
        drop_lines(part, &["SUMMARY"]);
        part.push(text(IcalPropKind::Summary, &new.title));
    }
    if task.due == new.due {
        return Ok(calendar.to_string());
    }
    if task.time.is_some() {
        bail!("a task that repeats can't be moved");
    }
    move_whole(&mut calendar, &outline, new.due)?;
    Ok(calendar.to_string())
}

/// Makes the task in `calendar` due at `due`.
fn move_whole(calendar: &mut IcalCst<'static>, outline: &Outline, due: Option<Due>) -> Result<()> {
    let mut todos = calendar.items.iter_mut().filter_map(todo);
    let whole = todos.nth(outline.whole).context("no task to change")?;
    drop_lines(whole, &["DUE", "DURATION"]);
    if !outline.keeps_start {
        drop_lines(whole, &["DTSTART"]);
    }
    let zone = put_due(whole, due)?;
    add_zone(calendar, zone);
    Ok(())
}

/// What a change to a task has to know of it.
struct Outline {
    /// Where the task itself is, counting the tasks.
    whole: usize,

    /// Whether each part is to have the new title.
    titled: Vec<bool>,

    /// Whether the time it starts still goes with the time it is due, which has to be after it and
    /// told the same way.
    keeps_start: bool,
}

/// What changing the task in `calendar` to `new` has to know.
fn outline(calendar: &IcalCst<'_>, new: &Todo) -> Result<Outline> {
    let calendar = calendar.decode();
    let todos = Todos::of(&calendar.components, LAST_YEAR).context("no task to change")?;
    let titles = todos.parts.iter();
    let titles = titles.map(|part| event_text(part, IcalPropKind::Summary));
    let old = event_text(todos.parts[todos.whole], IcalPropKind::Summary);
    let starts = todos.timeline.expand(i64::MIN, i64::MAX).next();
    let starts = starts.and_then(|time| {
        due(&IcalRecurInstant {
            end: time.start,
            ..time
        })
    });
    let keeps_start = starts.zip(new.due).is_some_and(|(start, due)| {
        let alike = matches!(start, Due::Day(_)) == matches!(due, Due::Day(_));
        alike && start.moment() <= due.moment()
    });
    Ok(Outline {
        whole: todos.whole,
        titled: titles.map(|title| title == old).collect(),
        keeps_start,
    })
}

/// Says in `part` that it is due, answering the time zone the calendar then has to describe.
fn put_due(part: &mut IcalCst<'_>, due: Option<Due>) -> Result<Option<IcalCst<'static>>> {
    match due {
        None => Ok(None),
        Some(Due::At(moment)) => put_moments(part, &[("DUE", moment)]),
        Some(Due::Day(date)) => {
            part.push_raw(&format!("DUE;VALUE=DATE:{}", day(date)))?;
            Ok(None)
        }
    }
}

/// Where in a calendar to say that a task is done.
struct Place {
    /// The part to say it in, counting the tasks.
    part: usize,

    /// The time to make a part of its own for out of that one, when the series has none for it.
    alone: Option<IcalRecurInstant>,
}

/// Where in `calendar` to say how far `task` is.
fn place(calendar: &IcalCst<'_>, task: &Task) -> Result<Place> {
    let calendar = calendar.decode();
    let last_year = task.due.map_or(LAST_YEAR, |due| civil(due.moment()).year());
    let todos = Todos::of(&calendar.components, last_year).context("no task to change")?;
    let Some(wanted) = task.time else {
        let part = todos.whole;
        return Ok(Place { part, alone: None });
    };
    let times = todos.timeline.expand(i64::MIN, i64::MAX);
    let mut times = times.take_while(|time| time.id.seconds() <= wanted);
    let time = times.find(|time| time.id.seconds() == wanted);
    let time = time.context("the task isn't to be done then")?;
    Ok(match todos.own(&time) {
        Some(part) => Place { part, alone: None },
        None if time.over => bail!("the task was changed that time in a way nitidus can't read"),
        None => Place {
            part: todos.whole,
            alone: Some(time),
        },
    })
}

/// The task `item` is, if it is one.
fn todo<'c>(item: &'c mut IcalItem<'static>) -> Option<&'c mut IcalCst<'static>> {
    let IcalItem::Component(part) = item else {
        return None;
    };
    let begins = part.begin.as_ref()?.raw_value_str();
    begins.eq_ignore_ascii_case(TASK).then_some(&mut **part)
}

/// Says in `part` that it is done at `now`, or not when `task` says it was.
fn put_progress(part: &mut IcalCst<'_>, task: &Task, now: Timestamp) -> Result<()> {
    let now = utc(now);
    drop_lines(part, &PROGRESS);
    if task.done {
        part.push_raw("STATUS:NEEDS-ACTION")?;
    } else {
        part.push_raw("STATUS:COMPLETED")?;
        part.push_raw(&format!("COMPLETED:{now}"))?;
        part.push_raw("PERCENT-COMPLETE:100")?;
    }
    replace(part, "DTSTAMP", &format!("DTSTAMP:{now}"))?;
    replace(part, "LAST-MODIFIED", &format!("LAST-MODIFIED:{now}"))
}

/// The one `time` of the series `whole`, as a part of its own.
fn single(whole: &IcalCst<'static>, time: &IcalRecurInstant) -> Result<IcalCst<'static>> {
    let written = |name: &str| lines(whole).find(|line| is(line, name));
    let (start, due) = (written("DTSTART"), written("DUE"));
    let anchor = start.or(due).context("the task has no date")?;
    let first = time.id.seconds();
    let last = first + (time.end - time.start);
    let mut added = vec![at("RECURRENCE-ID", anchor, first)?];
    if start.is_some() {
        added.push(at("DTSTART", anchor, first)?);
    }
    if due.is_some() || last > first {
        added.push(at("DUE", anchor, last)?);
    }
    let mut alone = whole.clone();
    drop_lines(&mut alone, &SERIES);
    for line in added {
        alone.push_raw(&line)?;
    }
    Ok(alone)
}

/// A `name` line for the time `seconds` on the clock of `like`, written as that is.
fn at(name: &str, like: &IcalLine<'_>, seconds: i64) -> Result<String> {
    let written = like.to_string();
    let value = like.raw_value_str();
    let head = written.trim_end().strip_suffix(value.as_ref());
    let params = head.and_then(|head| head.get(like.name.get().len()..));
    let params = params.context("the task's date can't be read")?;
    let time = civil(Timestamp::from_second(seconds)?);
    let time = match (value.contains('T'), value.ends_with('Z')) {
        (false, _) => time.strftime("%Y%m%d"),
        (true, false) => time.strftime("%Y%m%dT%H%M%S"),
        (true, true) => time.strftime("%Y%m%dT%H%M%SZ"),
    };
    Ok(format!("{name}{params}{time}"))
}

#[cfg(test)]
mod tests {
    use indoc::indoc;
    use jiff::ToSpan as _;
    use jiff::civil::date;
    use rstest::rstest;

    use super::*;

    /// A weekly task due by the end of an hour in Paris, whose first time is done.
    const BINS: &str = indoc! {r"
        BEGIN:VCALENDAR
        VERSION:2.0
        BEGIN:VTODO
        UID:bins@x.test
        DTSTAMP:20200101T000000Z
        DTSTART;TZID=Europe/Paris:20200601T180000
        DUE;TZID=Europe/Paris:20200601T190000
        RRULE:FREQ=WEEKLY
        SUMMARY:Bins
        X-KEPT:as it was
        END:VTODO
        BEGIN:VTODO
        UID:bins@x.test
        RECURRENCE-ID;TZID=Europe/Paris:20200601T180000
        DTSTART;TZID=Europe/Paris:20200601T180000
        DUE;TZID=Europe/Paris:20200601T190000
        STATUS:COMPLETED
        COMPLETED:20200601T170000Z
        SUMMARY:Bins
        END:VTODO
        END:VCALENDAR
    "};

    /// Noon here on `day` June 2020.
    fn june(day: i8) -> ZonedDateTime {
        let noon = date(2020, 6, day).at(12, 0, 0, 0);
        noon.to_zoned_datetime(TimeZone::system()).expect("a time")
    }

    /// How `text` is listed at `now`.
    fn listed(text: &str, now: &ZonedDateTime) -> Vec<Task> {
        read(text, Window::around(now.timestamp()), now)
    }

    /// The due day and state of each of `tasks`.
    fn told(tasks: &[Task]) -> Vec<(Option<String>, bool)> {
        let day = |due: Due| local(due.moment()).strftime("%-d %b").to_string();
        let tasks = tasks.iter();
        tasks.map(|task| (task.due.map(day), task.done)).collect()
    }

    /// A task with `lines` in it.
    fn task(lines: &str) -> String {
        let lines = lines.replace('\n', "\r\n");
        format!(
            "BEGIN:VCALENDAR\r\nBEGIN:VTODO\r\nUID:a\r\nSUMMARY:A\r\n{lines}\r\nEND:VTODO\r\nEND:VCALENDAR\r\n"
        )
    }

    #[rstest]
    #[case::due_a_day("DUE;VALUE=DATE:20200610", &[(Some("10 Jun"), false)])]
    #[case::due_a_time("DUE:20200610T120000Z", &[(Some("10 Jun"), false)])]
    #[case::whenever("PRIORITY:1", &[(None, false)])]
    #[case::done_today("STATUS:COMPLETED\nCOMPLETED:20200615T120000Z", &[(None, true)])]
    #[case::done_before("STATUS:COMPLETED\nCOMPLETED:20200612T120000Z", &[])]
    #[case::done_some_time("STATUS:COMPLETED\nDUE;VALUE=DATE:20200615", &[])]
    #[case::called_off("STATUS:CANCELLED", &[])]
    fn a_task_is_listed_until_it_is_done(
        #[case] lines: &str,
        #[case] expected: &[(Option<&str>, bool)],
    ) {
        let expected = expected.iter();
        let expected = expected.map(|&(due, done)| (due.map(str::to_owned), done));

        let tasks = listed(&task(lines), &june(15));

        assert_eq!(told(&tasks), expected.collect::<Vec<_>>());
    }

    #[rstest]
    #[case::before_it_is_due(2, "8 Jun")]
    #[case::the_day_it_is_due(8, "8 Jun")]
    #[case::once_missed(12, "8 Jun")]
    #[case::the_last_one_missed(30, "29 Jun")]
    fn a_repeating_task_is_listed_once(#[case] day: i8, #[case] due: &str) {
        let tasks = listed(BINS, &june(day));

        assert_eq!(told(&tasks), [(Some(due.to_owned()), false)]);
    }

    #[test]
    fn ticking_a_repeating_task_off_leaves_the_rest_of_the_series() {
        let now = june(30);
        let before = listed(BINS, &now);

        let ticked = tick(BINS, &before[0], now.timestamp()).expect("ticked");

        let id = "RECURRENCE-ID;TZID=Europe/Paris:20200629T180000";
        assert!(ticked.contains(id), "{ticked}");
        assert_eq!(ticked.matches("RRULE").count(), 1, "{ticked}");
        assert_eq!(ticked.matches("X-KEPT:as it was").count(), 2, "{ticked}");
        let after = listed(&ticked, &now);
        assert_eq!(
            told(&after),
            [
                (Some("29 Jun".to_owned()), true),
                (Some("6 Jul".to_owned()), false)
            ]
        );
    }

    #[test]
    fn the_last_time_ticked_off_ends_a_series() {
        let text = BINS.replace("FREQ=WEEKLY", "FREQ=WEEKLY;COUNT=2");
        let now = june(9);

        let ticked = tick(&text, &listed(&text, &now)[0], now.timestamp()).expect("ticked");

        assert_eq!(listed(&ticked, &(&now + 1.day())), []);
    }

    #[rstest]
    #[case::one(&task("DUE;VALUE=DATE:20200610"))]
    #[case::whenever(&task("PRIORITY:1"))]
    #[case::repeating(BINS)]
    #[case::repeating_by_day(&task("DTSTART;VALUE=DATE:20200601\nRRULE:FREQ=DAILY"))]
    fn what_was_ticked_off_by_mistake_can_be_taken_back(#[case] text: &str) {
        let now = june(15);
        let before = listed(text, &now);
        let ticked = tick(text, &before[0], now.timestamp()).expect("ticked");
        let done = listed(&ticked, &now);
        assert!(done[0].done, "{done:?}");

        let back = tick(&ticked, &done[0], now.timestamp()).expect("taken back");

        assert_eq!(listed(&back, &now), before);
        assert!(!back.contains("PERCENT-COMPLETE"), "{back}");
    }

    #[rstest]
    #[case::whenever(None)]
    #[case::a_day(Some(Due::Day(date(2020, 6, 19))))]
    #[case::a_time(Some(Due::At(june(19).timestamp())))]
    fn a_new_task_reads_back_as_planned(#[case] due: Option<Due>) {
        let todo = Todo {
            title: "Bread; milk, eggs".to_owned(),
            due,
        };

        let text = write(&todo, "a", june(15).timestamp()).expect("a task");

        let tasks = listed(&text, &june(15));
        assert_eq!(tasks.iter().map(Task::plan).collect::<Vec<_>>(), [todo]);
    }

    #[rstest]
    #[case::later(Some(20), true)]
    #[case::before_it_starts(Some(2), false)]
    #[case::whenever(None, false)]
    fn a_task_keeps_the_day_it_starts_while_that_makes_sense(
        #[case] day: Option<i8>,
        #[case] kept: bool,
    ) {
        let text = task("DTSTART;VALUE=DATE:20200605\nDUE;VALUE=DATE:20200610");
        let old = &listed(&text, &june(1))[0];
        let new = Todo {
            due: day.map(|day| Due::Day(date(2020, 6, day))),
            ..old.plan()
        };

        let changed = change(&text, old, &new, june(1).timestamp()).expect("changed");

        assert_eq!(listed(&changed, &june(1))[0].plan(), new);
        assert_eq!(changed.contains("DTSTART"), kept, "{changed}");
    }

    #[test]
    fn a_repeating_task_is_renamed_whole_but_not_moved() {
        let now = june(12);
        let old = &listed(BINS, &now)[0];
        let new = Todo {
            title: "Recycling".to_owned(),
            due: old.due,
        };

        let renamed = change(BINS, old, &new, now.timestamp()).expect("renamed");
        let moved = change(BINS, old, &Todo { due: None, ..new }, now.timestamp());

        assert_eq!(renamed.matches("SUMMARY:Recycling").count(), 2, "{renamed}");
        assert_eq!(listed(&renamed, &now)[0].due, old.due);
        assert!(moved.is_err());
    }
}
