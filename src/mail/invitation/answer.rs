//! Answering an invitation: the calendar object that tells the organizer (RFC 5546, `REPLY`).

use anyhow::{Context, Result};
use ical::component::vevent::VEVENT;
use ical::component::vtimezone::VTIMEZONE;
use ical::tree::cst::{IcalCst, IcalItem};
use ical::tree::line::IcalLine;
use jiff::Timestamp;
use serde::{Deserialize, Serialize};

use super::mail_address;

/// The properties an answer repeats, so the organizer's calendar knows which event it is about.
const REPEATED: [&str; 8] = [
    "UID",
    "SEQUENCE",
    "RECURRENCE-ID",
    "DTSTART",
    "DTEND",
    "DURATION",
    "SUMMARY",
    "ORGANIZER",
];

/// Whether the reader is coming.
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub enum Answer {
    /// They are.
    Yes,

    /// They may.
    Maybe,

    /// They aren't.
    No,
}

impl Answer {
    /// How the message giving it begins, in the words other calendars use.
    pub fn said(self) -> &'static str {
        match self {
            Self::Yes => "Accepted",
            Self::Maybe => "Tentatively accepted",
            Self::No => "Declined",
        }
    }

    /// The participation status it is written as.
    fn status(self) -> &'static str {
        match self {
            Self::Yes => "ACCEPTED",
            Self::Maybe => "TENTATIVE",
            Self::No => "DECLINED",
        }
    }
}

/// An answer to an invitation, to send with a draft.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct Rsvp {
    /// The iCalendar text answered.
    pub invitation: String,

    /// The answer.
    pub answer: Answer,

    /// The addresses the invitation was sent to.
    pub sent_to: Vec<String>,
}

impl Rsvp {
    /// The answer as iCalendar text, given at `now` by the account whose address is `own`.
    ///
    /// # Errors
    ///
    /// Fails when the invitation holds no event, or nothing says who was invited.
    pub fn calendar(&self, own: Option<&str>, now: Timestamp) -> Result<String> {
        let parsed = IcalCst::parse_recovering(&self.invitation);
        let calendar = parsed.calendars.first().context("no calendar to answer")?;
        let mut answer = IcalCst::v2();
        for line in ["PRODID:-//nitidus//nitidus//EN", "METHOD:REPLY"] {
            push(&mut answer, line)?;
        }
        for zone in calendar.components::<VTIMEZONE>() {
            answer.push_component(zone.clone());
        }
        let event = event(calendar).context("no event to answer")?;
        answer.push_component(self.answered(event, own, now)?);
        Ok(answer.to_string())
    }

    /// `event` with only who answers and what.
    fn answered<'a>(
        &self,
        event: &IcalCst<'a>,
        own: Option<&str>,
        now: Timestamp,
    ) -> Result<IcalCst<'a>> {
        let invited = self.invited(event, own);
        let invited = invited.context("the invitation doesn't say which address it is for")?;
        let mut answered = IcalCst::empty("VEVENT");
        push(
            &mut answered,
            &now.strftime("DTSTAMP:%Y%m%dT%H%M%SZ").to_string(),
        )?;
        for line in lines(event).filter(|line| REPEATED.iter().any(|name| is(line, name))) {
            answered.push_line(line.clone());
        }
        let status = self.answer.status();
        push(
            &mut answered,
            &format!("ATTENDEE;PARTSTAT={status}:mailto:{invited}"),
        )?;
        Ok(answered)
    }

    /// The address the reader was invited under: their own, else the one invited address the
    /// message went to, as when it came through an alias, else their own though it isn't listed.
    fn invited(&self, event: &IcalCst<'_>, own: Option<&str>) -> Option<String> {
        let attendees: Vec<String> = lines(event)
            .filter(|line| is(line, "ATTENDEE"))
            .filter_map(|line| mail_address(&line.raw_value_str()).map(str::to_owned))
            .collect();
        let listed = |wanted: &str| {
            let mut attendees = attendees.iter();
            attendees.find(|attendee| attendee.eq_ignore_ascii_case(wanted))
        };
        if let Some(attendee) = own.and_then(listed) {
            return Some(attendee.clone());
        }
        let mut reached = self.sent_to.iter().filter_map(|email| listed(email));
        match (reached.next(), reached.next()) {
            (Some(only), None) => Some(only.clone()),
            _ => own.and_then(|own| mail_address(&format!("mailto:{own}")).map(str::to_owned)),
        }
    }
}

/// The event answered: the whole series before a change to one of its days.
fn event<'c, 'a>(calendar: &'c IcalCst<'a>) -> Option<&'c IcalCst<'a>> {
    let whole = |event: &&IcalCst<'_>| !lines(event).any(|line| is(line, "RECURRENCE-ID"));
    let mut events = calendar.components::<VEVENT>();
    events
        .find(whole)
        .or_else(|| calendar.component::<VEVENT>())
}

/// The property lines of `component`, without those of the components in it.
fn lines<'c, 'a>(component: &'c IcalCst<'a>) -> impl Iterator<Item = &'c IcalLine<'a>> {
    component.items.iter().filter_map(|item| match item {
        IcalItem::Prop(line) => Some(line),
        IcalItem::Component(_) | IcalItem::Opaque(_) => None,
    })
}

/// Whether `line` is a `name` property.
fn is(line: &IcalLine<'_>, name: &str) -> bool {
    line.name.get().eq_ignore_ascii_case(name)
}

/// Adds the property written as `line` to `component`.
fn push(component: &mut IcalCst<'_>, line: &str) -> Result<()> {
    let pushed = component.push_raw(line);
    pushed.with_context(|| format!("write {line:?}"))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use insta::assert_snapshot;
    use rstest::rstest;

    use super::*;
    use crate::mail::fixtures::calendar;

    /// The answer `answer` to the fixture invitation, sent to `sent_to`.
    fn rsvp(answer: Answer, sent_to: &[&str]) -> Rsvp {
        Rsvp {
            invitation: calendar("REQUEST", "DTSTART:20200619T100000Z\r\n"),
            answer,
            sent_to: sent_to.iter().map(|&to| to.to_owned()).collect(),
        }
    }

    /// The moment every answer here is given.
    fn now() -> Timestamp {
        "2020-06-15T12:00:00Z".parse().expect("a timestamp")
    }

    #[test]
    fn an_answer_names_the_event_and_only_who_answers() {
        let answer = rsvp(Answer::Maybe, &[]).calendar(Some("rae@x.test"), now());

        assert_snapshot!(answer.expect("an answer").replace("\r\n", "\n"), @r"
        BEGIN:VCALENDAR
        VERSION:2.0
        PRODID:-//nitidus//nitidus//EN
        METHOD:REPLY
        BEGIN:VEVENT
        DTSTAMP:20200615T120000Z
        UID:review@x.test
        SEQUENCE:2
        DTSTART:20200619T100000Z
        SUMMARY:Design review\, part 2
        ORGANIZER;CN=Grace Hopper:mailto:grace@x.test
        ATTENDEE;PARTSTAT=TENTATIVE:mailto:rae@x.test
        END:VEVENT
        END:VCALENDAR
        ");
    }

    #[rstest]
    #[case::own_address(Some("BO@x.test"), &["rae@x.test"], "bo@x.test")]
    #[case::an_alias(Some("me@y.test"), &["rae@x.test"], "rae@x.test")]
    #[case::one_of_several(Some("me@y.test"), &["rae@x.test", "bo@x.test"], "me@y.test")]
    fn the_answer_is_given_for_the_address_invited(
        #[case] own: Option<&str>,
        #[case] sent_to: &[&str],
        #[case] invited: &str,
    ) {
        let answer = rsvp(Answer::Yes, sent_to).calendar(own, now());

        let answer = answer.expect("an answer");
        let line = format!("ATTENDEE;PARTSTAT=ACCEPTED:mailto:{invited}\r\n");
        assert!(answer.contains(&line), "{answer}");
    }

    #[test]
    fn without_an_address_there_is_no_answer() {
        let answer = rsvp(Answer::No, &[]).calendar(None, now());

        assert!(answer.is_err(), "{answer:?}");
    }
}
