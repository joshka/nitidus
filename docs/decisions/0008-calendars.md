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

## Consequences

- An event that repeats is renamed or deleted every time it repeats, and can't be moved.
- The last listing is in the local copy, so the calendar opens at once and can be read offline.
- Events are listed from a month back to a year ahead.

## Rejected

- [Calendula](https://github.com/pimalaya/calendula), Himalaya's sibling for calendars, run as
  Himalaya is ([decision 1](0001-himalaya-in-process.md)). Behind the same trait it took less code
  (about 245 lines against 375) and refused outdated writes just as well. But it is a program
  without a library, so it has to be installed, and it signs in again for each request: listing
  Fastmail took 1.7 seconds each time, against 0.75 the first time and 0.2 after that. It also
  doesn't say which calendars hold only tasks.
