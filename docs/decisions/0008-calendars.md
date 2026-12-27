# 8. Calendars

nitidus speaks CalDAV itself, through [io-webdav](https://crates.io/crates/io-webdav), on a thread
of its own. `src/calendar/` holds it behind one small trait, `Server`.

## Why apart from mail

Himalaya has no calendar commands, and few JMAP servers offer calendars. CalDAV is what most offer
instead, often with a password of its own, so the calendar has its own `[calendar]` settings and is
the same whichever mail account is open.

## Why in-process

- One connection stays open, so listing again takes one request per calendar, and nothing has to be
  installed.
- `ical-rs`, which already reads invitations, works out repeating events and time zones. A change
  edits the server's own text, so what nitidus doesn't know about an event stays in it.

## Writing

- A change or a deletion names the version it was made from. The server refuses it when someone else
  changed the event, and nitidus then lists again and says so.
- Nothing is shown as written before the server agrees, and there is no queue of offline writes as
  there is for mail: servers tell guests about changes, so one must not go out late or twice. What
  couldn't be written goes back in its form.
- A change to an event with guests, or to one that repeats, is asked about first.

## Tasks

Tasks are listed with events, as both say what a day holds. Servers often keep them in calendars of
their own, so what a calendar may hold decides where something new can go.

- Ticking one off is taken back with the same key, so it isn't asked about first. Those done today
  stay in sight for that.
- A repeating task is one text on the server. Ticking it off adds a change to that one time
  (`RECURRENCE-ID`) and leaves the rule alone. Moving the start on instead, as some clients do,
  would lose what was done when.
- A repeating task is listed once: the last time due by today, or else the next. Doing it makes up
  for those missed before it, so a holiday doesn't leave a row for every day.
- All tasks are fetched, the done ones too, as servers disagree on how to ask for only the open
  ones.

## Consequences

- An event or task that repeats is renamed or deleted every time it repeats, and can't be moved.
- The last listing is in the local copy, so the calendar opens at once and can be read offline.
- Events are listed from a month back to a year ahead.

## Rejected

- [Calendula](https://github.com/pimalaya/calendula), Himalaya's sibling for calendars, run as
  Himalaya is ([decision 1](0001-himalaya-in-process.md)). Behind the same trait it took less code
  (about 245 lines against 375) and refused outdated writes just as well. But it is a program
  without a library, so it has to be installed, and it signs in again for each request: listing
  Fastmail took 1.7 seconds each time, against 0.75 the first time and 0.2 after that. It also
  doesn't say which calendars hold only tasks.
