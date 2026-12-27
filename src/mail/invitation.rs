//! Invitations to events: what a message's calendar part says, and answering it.
//!
//! The part is an iCalendar object (RFC 5545) sent for one of the purposes of iTIP (RFC 5546).

mod answer;

use ical::component::{IcalComponent, IcalComponentKind};
use ical::ical::Ical;
use ical::param::IcalParam;
use ical::prop::IcalPropKind;
use ical::recur::IcalRecurDateTime;
use ical::recur::instant::{IcalRecurInstant, IcalRecurTimeline};
use ical::tree::cst::IcalCst;
use ical::tzdb;
use ical::value::IcalValue;
use jiff::civil::{Date, DateTime};
use jiff::tz::TimeZone;
use jiff::{Timestamp, ToSpan as _};
use serde::{Deserialize, Serialize};

pub use self::answer::{Answer, Rsvp};
use super::envelope::Address;

/// The last year time zones are worked out to. An event past it keeps that year's offset.
const LAST_YEAR: i32 = 2100;

/// The properties that place an event, without those that repeat it.
const PLACING: [IcalPropKind; 3] = [
    IcalPropKind::DtStart,
    IcalPropKind::DtEnd,
    IcalPropKind::Duration,
];

/// An event a message is about.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Invitation {
    /// What the message does about it.
    pub purpose: Purpose,

    /// What calendars know it by.
    pub uid: Option<String>,

    /// What it is called.
    pub title: String,

    /// When it is, the first time if it repeats.
    pub when: Option<When>,

    /// How often it repeats.
    pub repeats: Option<&'static str>,

    /// Where it is.
    pub place: Option<String>,

    /// Who holds it, and gets the answers.
    pub organizer: Option<Address>,
}

/// What a message does about an event.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Purpose {
    /// Asks whether the reader is coming.
    Asks,

    /// Calls it off.
    CallsOff,

    /// Only tells about it, as someone else's answer does.
    Tells,
}

/// When an event is.
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub enum When {
    /// From one moment to another.
    Hours(Timestamp, Timestamp),

    /// Whole days, the last one included.
    Days(Date, Date),
}

impl When {
    /// Its first moment and the first after it, whole days going by the clock here.
    pub fn bounds(self) -> (Timestamp, Timestamp) {
        match self {
            Self::Hours(start, end) => (start, end),
            Self::Days(first, last) => {
                let after = last.tomorrow().unwrap_or(last);
                (midnight(first), midnight(after))
            }
        }
    }
}

/// The moment `day` starts here.
fn midnight(day: Date) -> Timestamp {
    let start = day.to_zoned_datetime(TimeZone::system());
    start.map_or(Timestamp::MIN, |start| start.timestamp())
}

impl Invitation {
    /// The event in the iCalendar text `calendar`, `None` when there is none in it.
    pub fn read(calendar: &str) -> Option<Self> {
        let parsed = IcalCst::parse_recovering(calendar);
        let calendar = parsed.calendars.first()?.decode();
        let event = event(&calendar)?;
        Some(Self {
            purpose: purpose(&calendar),
            uid: event_text(event, IcalPropKind::Uid),
            title: event_text(event, IcalPropKind::Summary)
                .unwrap_or_else(|| "(untitled)".to_owned()),
            when: when(&calendar, event),
            repeats: value(event, IcalPropKind::RRule).and_then(repeats),
            place: event_text(event, IcalPropKind::Location),
            organizer: organizer(event),
        })
    }

    /// Whether it asks for an answer and says who gets it.
    pub fn can_be_answered(&self) -> bool {
        self.purpose == Purpose::Asks && self.organizer.is_some()
    }
}

/// The event `calendar` is about: the whole series before a change to one of its days.
fn event<'c, 'a>(calendar: &'c Ical<'a>) -> Option<&'c IcalComponent<'a>> {
    let events = || {
        let components = calendar.components.iter();
        components.filter(|component| component.name == IcalComponentKind::VEvent.into())
    };
    let whole = |event: &&IcalComponent<'_>| value(event, IcalPropKind::RecurrenceId).is_none();
    events().find(whole).or_else(|| events().next())
}

/// What the calendar's `METHOD` is for.
fn purpose(calendar: &Ical<'_>) -> Purpose {
    let method = calendar
        .props
        .iter()
        .find(|prop| prop.name == IcalPropKind::Method.into())
        .and_then(|prop| words(&prop.value));
    match method.as_deref().map(str::to_ascii_uppercase).as_deref() {
        Some("REQUEST") => Purpose::Asks,
        Some("CANCEL") => Purpose::CallsOff,
        _ => Purpose::Tells,
    }
}

/// The value of an event's first `kind` property.
fn value<'c, 'a>(event: &'c IcalComponent<'a>, kind: IcalPropKind) -> Option<&'c IcalValue<'a>> {
    let mut props = event.props.iter();
    props
        .find(|prop| prop.name == kind.into())
        .map(|prop| &prop.value)
}

/// The text of an event's `kind` property on one line, `None` when blank.
pub fn event_text(event: &IcalComponent<'_>, kind: IcalPropKind) -> Option<String> {
    value(event, kind).and_then(words)
}

/// A text value on one line, `None` when blank.
fn words(value: &IcalValue<'_>) -> Option<String> {
    let IcalValue::Text(text) = value else {
        return None;
    };
    one_line(&text.0)
}

/// `text` on one line without control characters, `None` when blank.
pub(super) fn one_line(text: &str) -> Option<String> {
    let words = text.split(|c: char| c.is_whitespace() || c.is_control());
    let words: Vec<&str> = words.filter(|word| !word.is_empty()).collect();
    (!words.is_empty()).then(|| words.join(" "))
}

/// Who holds the event, when that is a mail address.
fn organizer(event: &IcalComponent<'_>) -> Option<Address> {
    let mut props = event.props.iter();
    let organizer = props.find(|prop| prop.name == IcalPropKind::Organizer.into())?;
    let IcalValue::CalAddress(address) = &organizer.value else {
        return None;
    };
    let email = mail_address(&address.0)?.to_owned();
    let name = organizer.params.iter().find_map(|param| {
        if let IcalParam::Cn(name) = param {
            one_line(name)
        } else {
            None
        }
    });
    Some(Address { name, email })
}

/// The mail address of a `mailto:` calendar user, `None` for one that isn't a plain address.
fn mail_address(user: &str) -> Option<&str> {
    let scheme = user.get(..7)?;
    let email = user[7..].trim();
    let plain = |c: char| c.is_alphanumeric() || "@.!#$%&'*+-/=?^_`{|}~".contains(c);
    let valid = email.split('@').count() == 2 && email.chars().all(plain);
    (scheme.eq_ignore_ascii_case("mailto:") && valid).then_some(email)
}

/// When `event` is, in the zones `calendar` defines or names. Rules that repeat it are left out
/// first, so none a stranger wrote is ever walked.
fn when(calendar: &Ical<'_>, event: &IcalComponent<'_>) -> Option<When> {
    let mut once = event.clone();
    once.props
        .retain(|prop| PLACING.iter().any(|&kind| prop.name == kind.into()));
    let zones = tzdb::zones(&calendar.components, LAST_YEAR);
    let timeline = IcalRecurTimeline::of_component(&once, &zones);
    when_placed(&timeline.expand(i64::MIN, i64::MAX).next()?)
}

/// When `placed` is, one time of an event.
pub fn when_placed(placed: &IcalRecurInstant) -> Option<When> {
    if placed.date {
        return days(placed);
    }
    let moment = |seconds| {
        if placed.floating {
            floating(seconds)
        } else {
            Timestamp::from_second(seconds).ok()
        }
    };
    Some(When::Hours(moment(placed.start)?, moment(placed.end)?))
}

/// The days of an all-day event, whose end is the day after its last.
fn days(placed: &IcalRecurInstant) -> Option<When> {
    let first = civil(placed.start)?.date();
    let after = civil(placed.end)?.date();
    let last = after.checked_sub(1.day()).ok()?;
    Some(When::Days(first, last.max(first)))
}

/// `seconds` of a floating time as a moment: it names no zone and means the reader's own.
fn floating(seconds: i64) -> Option<Timestamp> {
    let local = civil(seconds)?.to_zoned_datetime(TimeZone::system()).ok()?;
    Some(local.timestamp())
}

/// `seconds` on a clock without a zone.
fn civil(seconds: i64) -> Option<DateTime> {
    let at = IcalRecurDateTime::from_seconds(seconds);
    let year = i16::try_from(at.year).ok()?;
    let [month, day] = [at.month, at.day].map(u8::cast_signed);
    let [hour, minute, second] = [at.hour, at.minute, at.second.min(59)].map(u8::cast_signed);
    DateTime::new(year, month, day, hour, minute, second, 0).ok()
}

/// How often a recurrence rule repeats, in a word.
fn repeats(rule: &IcalValue<'_>) -> Option<&'static str> {
    let IcalValue::Recur(rule) = rule else {
        return None;
    };
    let mut parts = rule.0.split(';');
    let every = parts.find_map(|part| part.strip_prefix("FREQ="))?;
    match every {
        "DAILY" => Some("daily"),
        "WEEKLY" => Some("weekly"),
        "MONTHLY" => Some("monthly"),
        "YEARLY" => Some("yearly"),
        _ => Some("often"),
    }
}

#[cfg(test)]
mod tests {
    use jiff::civil::date;
    use rstest::rstest;

    use super::*;
    use crate::mail::fixtures::calendar;

    /// The timestamp `text` names.
    fn at(text: &str) -> Timestamp {
        text.parse().expect("a timestamp")
    }

    #[test]
    fn an_invitation_says_what_when_where_and_who() {
        let event = Invitation::read(&calendar(
            "REQUEST",
            "DTSTART;TZID=America/New_York:20200619T100000\r\n\
             DTEND;TZID=America/New_York:20200619T110000\r\nRRULE:FREQ=WEEKLY\r\n",
        ));

        let expected = Invitation {
            purpose: Purpose::Asks,
            uid: Some("review@x.test".to_owned()),
            title: "Design review, part 2".to_owned(),
            when: Some(When::Hours(
                at("2020-06-19T14:00:00Z"),
                at("2020-06-19T15:00:00Z"),
            )),
            repeats: Some("weekly"),
            place: Some("Room 4".to_owned()),
            organizer: Some(Address {
                name: Some("Grace Hopper".to_owned()),
                email: "grace@x.test".to_owned(),
            }),
        };
        assert_eq!(event, Some(expected));
    }

    #[rstest]
    #[case::utc(
        "DTSTART:20200619T100000Z\r\nDURATION:PT30M\r\n",
        "2020-06-19T10:30:00Z"
    )]
    #[case::outlooks_zone(
        "DTSTART;TZID=Pacific Standard Time:20200619T100000\r\nDURATION:PT1H\r\n",
        "2020-06-19T18:00:00Z"
    )]
    fn an_event_ends_in_the_zone_it_names(#[case] placed: &str, #[case] end: &str) {
        let event = Invitation::read(&calendar("REQUEST", placed)).expect("an event");

        let Some(When::Hours(_, ended)) = event.when else {
            panic!("no hours: {event:?}");
        };
        assert_eq!(ended, at(end));
    }

    #[rstest]
    #[case::one("20200619", "20200620", date(2020, 6, 19))]
    #[case::several("20200619", "20200622", date(2020, 6, 21))]
    fn an_all_day_event_ends_on_its_last_day(
        #[case] start: &str,
        #[case] end: &str,
        #[case] last: Date,
    ) {
        let placed = format!("DTSTART;VALUE=DATE:{start}\r\nDTEND;VALUE=DATE:{end}\r\n");
        let event = Invitation::read(&calendar("REQUEST", &placed)).expect("an event");

        assert_eq!(event.when, Some(When::Days(date(2020, 6, 19), last)));
    }

    #[rstest]
    #[case::called_off("CANCEL", Purpose::CallsOff)]
    #[case::an_answer("REPLY", Purpose::Tells)]
    #[case::a_notice("PUBLISH", Purpose::Tells)]
    fn only_a_request_can_be_answered(#[case] method: &str, #[case] purpose: Purpose) {
        let event = Invitation::read(&calendar(method, "")).expect("an event");

        assert_eq!((event.purpose, event.can_be_answered()), (purpose, false));
    }

    #[rstest]
    #[case::upper_case("MAILTO:a@x.test", Some("a@x.test"))]
    #[case::a_web_page("https://x.test/a", None)]
    #[case::two("mailto:a@x.test,b@x.test", None)]
    #[case::short("a@x", None)]
    fn answers_go_only_to_one_mail_address(#[case] user: &str, #[case] email: Option<&str>) {
        assert_eq!(mail_address(user), email);
    }

    #[test]
    fn text_that_is_no_calendar_holds_no_event() {
        assert_eq!(Invitation::read("Hello\r\n"), None);
    }
}
