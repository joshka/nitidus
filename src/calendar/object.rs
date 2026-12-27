//! Events as the iCalendar text (RFC 5545) a `CalDAV` server keeps them in.
//!
//! A change rewrites only the lines it is about, so what nitidus doesn't know, such as alarms and
//! the answers of guests, stays as it was.

use anyhow::{Context, Result};
use ical::component::vevent::VEVENT;
use ical::component::vtimezone::VTIMEZONE;
use ical::component::{IcalComponent, IcalComponentKind};
use ical::prop::{IcalProp, IcalPropKind};
use ical::recur::instant::{IcalRecurInstant, IcalRecurTimeline};
use ical::tree::cst::{IcalCst, IcalItem};
use ical::tree::line::IcalLine;
use ical::tz::IcalTz;
use ical::tzdb;
use jiff::Timestamp;
use jiff::civil::Date;
use jiff::tz::TimeZone;

use super::{Event, Plan, Window};
use crate::mail::{When, event_text, when_placed};

/// The most times one event is listed, so that a rule repeating every second ends.
const MOST_TIMES: usize = 1000;

/// The lines that say when an event is.
const TIMES: [&str; 3] = ["DTSTART", "DTEND", "DURATION"];

/// Every time the event in `text` happens in `window`, but for those called off. Its calendar and
/// what the server knows it by aren't in the text, and are left blank.
pub fn read(text: &str, window: Window) -> Vec<Event> {
    let parsed = IcalCst::parse_recovering(text);
    let Some(calendar) = parsed.calendars.first().map(IcalCst::decode) else {
        return Vec::new();
    };
    let last_year = window.until.to_zoned_datetime(TimeZone::UTC).year();
    let zones = tzdb::zones(&calendar.components, last_year.into());
    let parts = calendar.components.iter();
    let events: Vec<&IcalComponent<'_>> = parts
        .filter(|part| part.name == IcalComponentKind::VEvent.into())
        .collect();
    let mut wholes = events.iter();
    let whole = wholes.find(|event| !has(event, IcalPropKind::RecurrenceId));
    let Some(&whole) = whole.or(events.first()) else {
        return Vec::new();
    };
    let timeline = timeline(&calendar.components, whole, &zones);
    let times = timeline.expand(window.from.as_second(), window.until.as_second());
    times
        .take(MOST_TIMES)
        .filter_map(|time| {
            let own = events.iter().find(|event| replaces(event, &time, &zones));
            happening(own.unwrap_or(&whole), whole, &time)
        })
        .collect()
}

/// When `event`, one of `parts`, happens, with the changes `parts` make to single days.
pub fn timeline(
    parts: &[IcalComponent<'_>],
    event: &IcalComponent<'_>,
    zones: &[IcalTz],
) -> IcalRecurTimeline {
    match event_text(event, IcalPropKind::Uid) {
        Some(uid) => IcalRecurTimeline::of_uid(parts, &uid, zones),
        None => IcalRecurTimeline::of_component(event, zones),
    }
}

/// Whether `event` is what was made of the one `time` of a repeating event.
pub fn replaces(event: &IcalComponent<'_>, time: &IcalRecurInstant, zones: &[IcalTz]) -> bool {
    if !time.over || !has(event, IcalPropKind::RecurrenceId) {
        return false;
    }
    let alone = IcalRecurTimeline::of_component(event, zones);
    let mut placed = alone.expand(time.start, time.end.max(time.start + 1));
    placed.any(|own| own.start == time.start && own.end == time.end)
}

/// The event at `time` as `event` tells it, part of the series `whole`. `None` when it is off.
fn happening(
    event: &IcalComponent<'_>,
    whole: &IcalComponent<'_>,
    time: &IcalRecurInstant,
) -> Option<Event> {
    let says = |kind, word: &str| {
        let text = event_text(event, kind);
        text.is_some_and(|text| text.eq_ignore_ascii_case(word))
    };
    if says(IcalPropKind::Status, "CANCELLED") {
        return None;
    }
    let guests = event.props.iter();
    let guests = guests.filter(|prop| prop.name == IcalPropKind::Attendee.into());
    Some(Event {
        calendar: String::new(),
        id: String::new(),
        etag: None,
        uid: event_text(whole, IcalPropKind::Uid),
        title: event_text(event, IcalPropKind::Summary).unwrap_or_else(|| "(untitled)".to_owned()),
        when: when_placed(time)?,
        place: event_text(event, IcalPropKind::Location),
        repeats: repeats(whole),
        guests: guests.count(),
        free: says(IcalPropKind::Transp, "TRANSPARENT"),
    })
}

/// Whether `event` happens more than once.
pub fn repeats(event: &IcalComponent<'_>) -> bool {
    has(event, IcalPropKind::RRule) || has(event, IcalPropKind::RDate)
}

/// Whether `event` has a `kind` property.
pub fn has(event: &IcalComponent<'_>, kind: IcalPropKind) -> bool {
    event.props.iter().any(|prop| prop.name == kind.into())
}

/// A name for an event made at `now` that no other has.
pub fn new_uid(now: Timestamp) -> String {
    format!("{:x}-{:x}-nitidus", now.as_nanosecond(), std::process::id())
}

/// A new event as `plan` says, known as `uid` and made at `now`.
pub fn write(plan: &Plan, uid: &str, now: Timestamp) -> Result<String> {
    let mut calendar = IcalCst::v2();
    calendar.push_raw("PRODID:-//nitidus//nitidus//EN")?;
    let mut event = IcalCst::empty("VEVENT");
    event.push(text(IcalPropKind::Uid, uid));
    event.push_raw(&format!("DTSTAMP:{}", utc(now)))?;
    event.push(text(IcalPropKind::Summary, &plan.title));
    if let Some(place) = &plan.place {
        event.push(text(IcalPropKind::Location, place));
    }
    let zone = put_times(&mut event, plan.when)?;
    add_zone(&mut calendar, zone);
    calendar.push_component(event);
    Ok(calendar.to_string())
}

/// The event in `held` with what differs between `old` and `new` made as `new` says, at `now`.
///
/// # Errors
///
/// Fails when `held` holds no event.
pub fn change(held: &str, old: &Plan, new: &Plan, now: Timestamp) -> Result<String> {
    let parsed = IcalCst::parse_recovering(held).calendars.into_iter().next();
    let mut calendar = parsed.context("no calendar to change")?.into_static();
    let event = whole_event(&mut calendar).context("no event to change")?;
    replace(event, "DTSTAMP", &format!("DTSTAMP:{}", utc(now)))?;
    if old.title != new.title {
        drop_lines(event, &["SUMMARY"]);
        event.push(text(IcalPropKind::Summary, &new.title));
    }
    if old.place != new.place {
        drop_lines(event, &["LOCATION"]);
        if let Some(place) = &new.place {
            event.push(text(IcalPropKind::Location, place));
        }
    }
    if old.when != new.when {
        drop_lines(event, &TIMES);
        let zone = put_times(event, new.when)?;
        let next = sequence(event) + 1;
        replace(event, "SEQUENCE", &format!("SEQUENCE:{next}"))?;
        add_zone(&mut calendar, zone);
    }
    Ok(calendar.to_string())
}

/// The event itself rather than a change to one of the days it repeats on, unless that is all there
/// is, as for someone invited to one day.
fn whole_event<'c>(calendar: &'c mut IcalCst<'static>) -> Option<&'c mut IcalCst<'static>> {
    let whole = |event: &&IcalCst<'_>| !lines(event).any(|line| is(line, "RECURRENCE-ID"));
    let at = calendar
        .components::<VEVENT>()
        .position(|event| whole(&event));
    let events = calendar.items.iter_mut().filter_map(|item| match item {
        IcalItem::Component(part) if is_event(part) => Some(&mut **part),
        IcalItem::Component(_) | IcalItem::Prop(_) | IcalItem::Opaque(_) => None,
    });
    events.into_iter().nth(at.unwrap_or_default())
}

/// Whether `part` is an event.
fn is_event(part: &IcalCst<'_>) -> bool {
    let begins = part.begin.as_ref();
    begins.is_some_and(|line| line.raw_value_str().eq_ignore_ascii_case("VEVENT"))
}

/// The property lines of `event`, without those of the alarms in it.
pub fn lines<'c, 'a>(event: &'c IcalCst<'a>) -> impl Iterator<Item = &'c IcalLine<'a>> {
    event.items.iter().filter_map(|item| match item {
        IcalItem::Prop(line) => Some(line),
        IcalItem::Component(_) | IcalItem::Opaque(_) => None,
    })
}

/// Whether `line` is a `name` property.
pub fn is(line: &IcalLine<'_>, name: &str) -> bool {
    line.name.get().eq_ignore_ascii_case(name)
}

/// Takes the `names` properties off `event`.
pub fn drop_lines(event: &mut IcalCst<'_>, names: &[&str]) {
    event.items.retain(|item| match item {
        IcalItem::Prop(line) => !names.iter().any(|name| is(line, name)),
        IcalItem::Component(_) | IcalItem::Opaque(_) => true,
    });
}

/// Puts `line` in place of the `name` property of `event`.
pub fn replace(event: &mut IcalCst<'_>, name: &str, line: &str) -> Result<()> {
    drop_lines(event, &[name]);
    event.push_raw(line)?;
    Ok(())
}

/// How many times `event` was moved before.
fn sequence(event: &IcalCst<'_>) -> u32 {
    let mut lines = lines(event);
    let line = lines.find(|line| is(line, "SEQUENCE"));
    let count = line.and_then(|line| line.raw_value_str().trim().parse().ok());
    count.unwrap_or_default()
}

/// Says in `event` that it is at `when`, answering the time zone the calendar then has to describe.
fn put_times(event: &mut IcalCst<'_>, when: When) -> Result<Option<IcalCst<'static>>> {
    match when {
        When::Hours(start, end) => put_moments(event, &[("DTSTART", start), ("DTEND", end)]),
        When::Days(first, last) => put_days(event, first, last).map(|()| None),
    }
}

/// Adds a line of each name for its moment to `part`, on the clock here, answering the time zone
/// the calendar then has to describe.
pub fn put_moments(
    part: &mut IcalCst<'_>,
    moments: &[(&str, Timestamp)],
) -> Result<Option<IcalCst<'static>>> {
    let here = TimeZone::system();
    let name = here.iana_name().filter(|&name| name != "UTC");
    let described = name.zip(moments.first()).and_then(|(name, (_, moment))| {
        let zone = tzdb::vtimezone(name, moment.as_second())?;
        Some((name, zone))
    });
    let Some((name, zone)) = described else {
        for (line, moment) in moments {
            part.push_raw(&format!("{line}:{}", utc(*moment)))?;
        }
        return Ok(None);
    };
    for (line, moment) in moments {
        let there = moment.to_zoned_datetime(here.clone());
        let there = there.strftime("%Y%m%dT%H%M%S");
        part.push_raw(&format!("{line};TZID={name}:{there}"))?;
    }
    Ok(Some(zone))
}

/// Says in `event` that it takes the days from `first` to `last`.
fn put_days(event: &mut IcalCst<'_>, first: Date, last: Date) -> Result<()> {
    let after = last.tomorrow().unwrap_or(last);
    event.push_raw(&format!("DTSTART;VALUE=DATE:{}", day(first)))?;
    event.push_raw(&format!("DTEND;VALUE=DATE:{}", day(after)))?;
    Ok(())
}

/// Has `calendar` describe `zone`, before its events, unless it does already.
pub fn add_zone(calendar: &mut IcalCst<'static>, zone: Option<IcalCst<'static>>) {
    let name = |zone: &IcalCst<'_>| {
        let mut lines = lines(zone);
        let line = lines.find(|line| is(line, "TZID"));
        line.map(|line| line.raw_value_str().into_owned())
    };
    let Some(zone) = zone else {
        return;
    };
    let known = calendar
        .components::<VTIMEZONE>()
        .any(|known| name(known) == name(&zone));
    if known {
        return;
    }
    let parts = calendar.items.iter();
    let first = parts.take_while(|item| !matches!(item, IcalItem::Component(_)));
    let first = first.count();
    let zone = IcalItem::Component(Box::new(zone));
    calendar.items.insert(first, zone);
}

/// A `kind` property that says `text`.
pub fn text(kind: IcalPropKind, text: &str) -> IcalProp<'static> {
    IcalProp::text(kind, Vec::new(), text.to_owned())
}

/// `moment` as iCalendar writes it.
pub fn utc(moment: Timestamp) -> String {
    moment.strftime("%Y%m%dT%H%M%SZ").to_string()
}

/// `day` as iCalendar writes it.
pub fn day(day: Date) -> String {
    day.strftime("%Y%m%d").to_string()
}

#[cfg(test)]
mod tests {
    use indoc::indoc;
    use jiff::civil::date;

    use super::*;

    /// June 2020.
    fn june() -> Window {
        Window {
            from: at("2020-06-01T00:00:00Z"),
            until: at("2020-07-01T00:00:00Z"),
        }
    }

    /// The moment `text` names.
    fn at(text: &str) -> Timestamp {
        text.parse().expect("a timestamp")
    }

    /// A weekly event with guests and an alarm, whose second time was moved and renamed, whose
    /// third is left out, and whose fourth is called off.
    const WEEKLY: &str = indoc! {r"
            BEGIN:VCALENDAR
            VERSION:2.0
            BEGIN:VEVENT
            UID:weekly@x.test
            DTSTAMP:20200101T000000Z
            SEQUENCE:4
            DTSTART:20200601T090000Z
            DURATION:PT30M
            RRULE:FREQ=WEEKLY;COUNT=5
            EXDATE:20200615T090000Z
            SUMMARY:Planning\, weekly
            ATTENDEE;PARTSTAT=ACCEPTED:mailto:ada@x.test
            X-KEPT:as it was
            BEGIN:VALARM
            ACTION:DISPLAY
            TRIGGER:-PT5M
            END:VALARM
            END:VEVENT
            BEGIN:VEVENT
            UID:weekly@x.test
            RECURRENCE-ID:20200608T090000Z
            DTSTART:20200609T100000Z
            DTEND:20200609T110000Z
            SUMMARY:Planning a day late
            END:VEVENT
            BEGIN:VEVENT
            UID:weekly@x.test
            RECURRENCE-ID:20200622T090000Z
            DTSTART:20200622T090000Z
            DTEND:20200622T093000Z
            STATUS:CANCELLED
            SUMMARY:Planning\, weekly
            END:VEVENT
            END:VCALENDAR
        "};

    /// [`WEEKLY`] with the line ends servers use.
    fn weekly() -> String {
        WEEKLY.replace('\n', "\r\n")
    }

    #[test]
    fn a_repeating_event_is_listed_each_time_it_happens_as_it_is_then() {
        let events = read(&weekly(), june());

        let told: Vec<_> = events
            .iter()
            .map(|event| (event.title.as_str(), event.starts().to_string()))
            .collect();
        assert_eq!(
            told,
            [
                ("Planning, weekly", "2020-06-01T09:00:00Z".to_owned()),
                ("Planning a day late", "2020-06-09T10:00:00Z".to_owned()),
                ("Planning, weekly", "2020-06-29T09:00:00Z".to_owned()),
            ]
        );
        assert!(events.iter().all(|event| event.repeats), "{events:?}");
        assert_eq!(events[0].guests, 1);
    }

    #[test]
    fn a_new_event_reads_back_as_planned() {
        let plan = Plan {
            title: "Lunch; bring cake, please".to_owned(),
            when: When::Hours(at("2020-06-19T11:00:00Z"), at("2020-06-19T12:00:00Z")),
            place: Some("Café".to_owned()),
        };

        let text = write(&plan, "lunch", at("2020-06-15T12:00:00Z")).expect("an event");

        let events = read(&text, june());
        assert_eq!(events.iter().map(Event::plan).collect::<Vec<_>>(), [plan]);
    }

    #[test]
    fn a_change_of_name_leaves_every_other_line_as_it_was() {
        let old = read(&weekly(), june())[0].plan();
        let new = Plan {
            title: "Retro".to_owned(),
            ..old.clone()
        };
        let now = at("2020-06-15T12:00:00Z");

        let changed = change(&weekly(), &old, &new, now).expect("changed");

        let before = weekly();
        let gone: Vec<&str> = before
            .lines()
            .filter(|line| !changed.contains(line))
            .collect();
        assert_eq!(gone, ["DTSTAMP:20200101T000000Z"]);
        assert_eq!(read(&changed, june())[0].title, "Retro");
    }

    #[test]
    fn a_change_of_time_counts_as_a_move_and_can_make_it_whole_days() {
        let held = weekly().replace("RRULE:FREQ=WEEKLY;COUNT=5\r\n", "");
        let old = read(&held, june())[0].plan();
        let days = When::Days(date(2020, 6, 3), date(2020, 6, 4));
        let new = Plan {
            when: days,
            ..old.clone()
        };
        let now = at("2020-06-15T12:00:00Z");

        let changed = change(&held, &old, &new, now).expect("changed");

        assert!(changed.contains("SEQUENCE:5\r\n"), "{changed}");
        assert!(!changed.contains("DURATION"), "{changed}");
        let whens: Vec<_> = read(&changed, june()).iter().map(|e| e.when).collect();
        assert!(whens.contains(&days), "{whens:?}");
    }

    #[test]
    fn text_without_an_event_lists_none_and_cannot_be_changed() {
        let plan = read(&weekly(), june())[0].plan();

        assert_eq!(read("Hello\r\n", june()), []);
        assert!(change("Hello\r\n", &plan, &plan, at("2020-06-15T12:00:00Z")).is_err());
    }
}
