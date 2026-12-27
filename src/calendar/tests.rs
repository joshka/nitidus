//! What a way to the calendars has to do, against the demo's server.

use jiff::civil::date;
use jiff::tz::TimeZone;
use jiff::{ToSpan as _, ZonedDateTime};

use super::*;
use crate::demo;
use crate::mail::When;

/// The demo's calendars, and everything listed in them.
fn listed() -> (Box<dyn Server>, Agenda) {
    let account = demo::calendars().expect("the demo's calendars");
    let mut server = server(&account);
    let agenda = relist(server.as_mut());
    (server, agenda)
}

/// Everything around now.
fn relist(server: &mut dyn Server) -> Agenda {
    list(server, Window::around(Timestamp::now())).expect("a listing")
}

/// The first event called `title`.
fn find(agenda: &Agenda, title: &str) -> Option<Event> {
    let mut events = agenda.events.iter();
    events.find(|event| event.title == title).cloned()
}

/// Two in the morning tomorrow, for an hour.
fn soon() -> When {
    let hour = ZonedDateTime::now()
        .start_of_day()
        .expect("a day")
        .timestamp();
    When::Hours(hour + 26.hours(), hour + 27.hours())
}

#[test]
fn every_calendar_is_listed_with_each_time_of_what_repeats() {
    let (_server, agenda) = listed();

    let names: Vec<_> = agenda.calendars.iter().map(|c| c.name.as_str()).collect();
    let lunch = find(&agenda, "Lunch with Barbara").expect("the lunch");
    let choirs = agenda.events.iter().filter(|event| event.title == "Choir");

    assert_eq!(names, ["Home", "Tasks", "Work"]);
    assert_eq!((lunch.guests, lunch.repeats), (1, false));
    assert!(choirs.count() > 50, "a year of them");
}

#[test]
fn an_event_is_made_changed_and_deleted() {
    let (mut server, _) = listed();
    let plan = Plan {
        title: "--help, a talk; part 1".to_owned(),
        when: soon(),
        place: Some("Hall".to_owned()),
    };
    server.create("home", &plan).expect("made");
    let made = find(&relist(server.as_mut()), &plan.title).expect("the talk");
    let days = When::Days(date(2027, 1, 4), date(2027, 1, 5));
    let moved = Plan {
        title: "A talk".to_owned(),
        when: days,
        place: None,
    };

    server.change(&made, &moved).expect("changed");
    let changed = find(&relist(server.as_mut()), "A talk");
    let changed = changed
        .or_else(|| outside(server.as_mut(), days))
        .expect("moved");
    server.delete(&changed).expect("deleted");

    assert_eq!((made.plan(), changed.plan()), (plan, moved));
    assert_eq!(outside(server.as_mut(), days), None);
}

/// The talk once it is at `when`, which may not be around now.
fn outside(server: &mut dyn Server, when: When) -> Option<Event> {
    let When::Days(first, last) = when else {
        return None;
    };
    let midnight = |day: jiff::civil::Date| {
        let start = day.to_zoned_datetime(TimeZone::UTC).expect("a day");
        start.timestamp()
    };
    let window = Window {
        from: midnight(first),
        until: midnight(last) + 48.hours(),
    };
    let listed = server.events("home", window).expect("events");
    listed.into_iter().find(|event| event.title == "A talk")
}

#[test]
fn a_write_from_an_old_version_is_refused_and_changes_nothing() {
    let (mut server, agenda) = listed();
    let old = find(&agenda, "Dentist").expect("the dentist");
    let called = |title: &str| Plan {
        title: title.to_owned(),
        ..old.plan()
    };
    server
        .change(&old, &called("Dentist, moved"))
        .expect("changed");

    let change = server.change(&old, &called("Mine")).expect_err("a refusal");
    let delete = server.delete(&old).expect_err("a refusal");

    assert!(change.is::<ChangedMeanwhile>(), "{change:#}");
    assert!(delete.is::<ChangedMeanwhile>(), "{delete:#}");
    assert!(find(&relist(server.as_mut()), "Dentist, moved").is_some());
}

#[test]
fn a_server_that_is_not_there_was_not_reached() {
    let account = CalendarAccount {
        server: "http://127.0.0.1:9/".to_owned(),
        ..demo::calendars().expect("the demo's calendars")
    };

    let error = server(&account).calendars().expect_err("no server");

    let reach = crate::mail::Reach::of(&error);
    assert_eq!(reach, crate::mail::Reach::Unreached, "{error:#}");
}

#[test]
fn a_wrong_password_is_named_as_the_trouble() {
    let mut account = demo::calendars().expect("the demo's calendars");
    account.password.command = "echo wrong".to_owned();

    let error = server(&account).calendars().expect_err("a refusal");

    let said = "the calendar server refused the username or password";
    assert_eq!(error.to_string(), said);
}

#[test]
fn a_task_is_ticked_off_unless_it_was_changed_meanwhile() {
    let (mut server, agenda) = listed();
    let find = |agenda: &Agenda| {
        let mut tasks = agenda.tasks.iter();
        tasks.find(|task| task.title == "Water the plants").cloned()
    };
    let plants = find(&agenda).expect("the plants");

    server.tick(&plants).expect("ticked off");
    let again = server.tick(&plants).expect_err("a refusal");

    assert!(again.is::<ChangedMeanwhile>(), "{again:#}");
    let after = relist(server.as_mut()).tasks.into_iter();
    let after = after.filter(|task| task.id == plants.id);
    let done: Vec<bool> = after.map(|task| task.done).collect();
    assert_eq!(done, [true, false], "done today, and to do next week");
}
