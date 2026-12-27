//! A `CalDAV` server on localhost with the demo's calendars, kept in memory. It speaks as much of
//! the protocol as listing and writing events takes, and refuses a write made from an old version,
//! as real servers do.

use std::collections::BTreeMap;
use std::io::{self, BufRead as _, BufReader, Read as _, Write as _};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;

use anyhow::{Context, Result};
use jiff::civil::{Date, DateTime};
use jiff::{ToSpan as _, ZonedDateTime};

use super::maildir::friday;
use crate::calendar::{CalendarAccount, Password};

/// The calendars, by id, name and what they hold.
const CALENDARS: [(&str, &str, &str); 3] = [
    ("home", "Home", "VEVENT"),
    ("work", "Work", "VEVENT"),
    ("tasks", "Tasks", TASK),
];

/// What the calendar for tasks holds.
const TASK: &str = "VTODO";

/// The demo's tasks: their ids, titles, and days from today they are due with any other lines.
const TASKS: [(&str, &str, Option<i64>, &str); 5] = [
    ("passport", "Renew passport", Some(-2), ""),
    ("plants", "Water the plants", Some(0), "RRULE:FREQ=WEEKLY"),
    ("slides", "Slides for Grace", Some(0), ""),
    ("gutters", "Clear the gutters", None, ""),
    ("rent", "Pay the rent", Some(5), "RRULE:FREQ=MONTHLY"),
];

/// Where the calendars are on the server.
const HOME: &str = "/calendars/";

/// The namespaces of every answer.
const SPACES: &str = "xmlns:D=\"DAV:\" xmlns:C=\"urn:ietf:params:xml:ns:caldav\"";

/// What a request signs in with: `rae:sesame`, encoded.
const SIGNED_IN: &str = "Basic cmFlOnNlc2FtZQ==";

/// One of the demo's events.
struct Sketch {
    /// The calendar's id and the event's own.
    id: (&'static str, &'static str),

    /// Days from the Monday before the Friday to come.
    day: i64,

    /// The hour and minute it starts.
    at: (i8, i8),

    /// The minutes it takes, none for the whole day.
    minutes: i64,

    /// Its title and place.
    what: (&'static str, &'static str),

    /// Any other lines.
    more: &'static str,
}

/// The demo's events.
const EVENTS: [Sketch; 9] = [
    Sketch {
        id: ("work", "standup"),
        day: -7,
        at: (9, 15),
        minutes: 15,
        what: ("Standup", "Video"),
        more: "RRULE:FREQ=WEEKLY;BYDAY=MO,TU,WE,TH,FR",
    },
    Sketch {
        id: ("home", "dentist"),
        day: 4,
        at: (10, 30),
        minutes: 45,
        what: ("Dentist", "12 Mill Lane"),
        more: "",
    },
    Sketch {
        id: ("work", "lunch"),
        day: 4,
        at: (12, 30),
        minutes: 60,
        what: ("Lunch with Barbara", "Canteen"),
        more: "ATTENDEE;CN=Barbara Liskov:mailto:barbara@clu.test",
    },
    Sketch {
        id: ("home", "choir"),
        day: -6,
        at: (19, 0),
        minutes: 90,
        what: ("Choir", "St Mary's Hall"),
        more: "RRULE:FREQ=WEEKLY",
    },
    Sketch {
        id: ("work", "retro"),
        day: 7,
        at: (14, 0),
        minutes: 60,
        what: ("Compiler retro", "Room 4"),
        more: "ATTENDEE;CN=Grace Hopper:mailto:grace@cobol.test\r\nATTENDEE;CN=Ada Lovelace:mailto:ada@analytical.test",
    },
    Sketch {
        id: ("home", "train"),
        day: 9,
        at: (7, 40),
        minutes: 160,
        what: ("Train to York", "Platform 3"),
        more: "",
    },
    Sketch {
        id: ("home", "york"),
        day: 9,
        at: (0, 0),
        minutes: 0,
        what: ("York with Katherine", ""),
        more: "TRANSP:TRANSPARENT",
    },
    Sketch {
        id: ("work", "deadline"),
        day: 11,
        at: (0, 0),
        minutes: 0,
        what: ("Patent draft due", ""),
        more: "",
    },
    Sketch {
        id: ("home", "dinner"),
        day: 12,
        at: (19, 30),
        minutes: 120,
        what: ("Dinner at Ada's", ""),
        more: "",
    },
];

/// The task `id` as iCalendar text, with `more` lines.
fn task(id: &str, title: &str, due: Option<Date>, more: &str) -> String {
    let due = due.map(|due| due.strftime("%Y%m%d").to_string());
    let dated = |due| format!("DTSTART;VALUE=DATE:{due}\r\nDUE;VALUE=DATE:{due}");
    let lines = [
        "BEGIN:VCALENDAR",
        "VERSION:2.0",
        "PRODID:-//nitidus//demo//EN",
        &format!("BEGIN:{TASK}"),
        &format!("UID:{id}@nitidus.test"),
        "DTSTAMP:20200101T000000Z",
        &due.map_or_default(dated),
        &format!("SUMMARY:{title}"),
        more,
        &format!("END:{TASK}"),
        "END:VCALENDAR\r\n",
    ];
    let lines = lines.into_iter().filter(|line| !line.is_empty());
    lines.collect::<Vec<_>>().join("\r\n")
}

/// An event or task as the server keeps it.
struct Kept {
    /// Its version.
    etag: u64,

    /// Its iCalendar text.
    text: String,
}

/// What the server holds: events by their path, and the last version given out.
#[derive(Default)]
struct Shelf {
    /// The events.
    events: BTreeMap<String, Kept>,

    /// The last version.
    version: u64,
}

/// One request.
struct Asked {
    /// The method.
    method: String,

    /// The path.
    path: String,

    /// The headers, their names in lowercase.
    headers: BTreeMap<String, String>,

    /// The body.
    body: String,
}

/// One answer: the status line, a header line or none, and the body.
type Said = (&'static str, String, String);

/// The account that reaches the server on `port`.
pub fn account(port: u16) -> CalendarAccount {
    CalendarAccount {
        server: format!("http://127.0.0.1:{port}/"),
        username: "rae".to_owned(),
        password: Password {
            command: "echo sesame".to_owned(),
        },
    }
}

/// Starts the server on a free localhost port with events around `now`, returning the port.
pub fn start(now: &ZonedDateTime) -> Result<u16> {
    let listener = TcpListener::bind("127.0.0.1:0").context("bind the calendar server")?;
    let address = listener.local_addr();
    let port = address.context("read the calendar server's port")?.port();
    let shelf = Arc::new(Mutex::new(Shelf::stocked(now)));
    thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let shelf = Arc::clone(&shelf);
            thread::spawn(move || {
                let _hung_up = serve(&stream, &shelf);
            });
        }
    });
    Ok(port)
}

/// Answers requests on one connection until it closes.
fn serve(stream: &TcpStream, shelf: &Mutex<Shelf>) -> io::Result<()> {
    let mut reader = BufReader::new(stream.try_clone()?);
    let mut writer = stream.try_clone()?;
    while let Some(asked) = read(&mut reader)? {
        let answer = shelf
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .answer(&asked);
        let (status, header, body) = answer;
        let length = body.len();
        let head = format!(
            "HTTP/1.1 {status}\r\nContent-Type: application/xml; charset=utf-8\r\n{header}Content-Length: {length}\r\n\r\n"
        );
        writer.write_all(format!("{head}{body}").as_bytes())?;
    }
    Ok(())
}

/// Reads one request, `None` once the connection has closed.
fn read(reader: &mut BufReader<TcpStream>) -> io::Result<Option<Asked>> {
    let mut first = String::new();
    if reader.read_line(&mut first)? == 0 {
        return Ok(None);
    }
    let mut headers = BTreeMap::new();
    loop {
        let mut line = String::new();
        reader.read_line(&mut line)?;
        let Some((name, value)) = line.split_once(':') else {
            break;
        };
        headers.insert(name.to_lowercase(), value.trim().to_owned());
    }
    let length = headers.get("content-length");
    let length = length.and_then(|length| length.parse().ok());
    let mut body = vec![0; length.unwrap_or_default()];
    reader.read_exact(&mut body)?;
    let mut words = first.split_whitespace().map(str::to_owned);
    Ok(Some(Asked {
        method: words.next().unwrap_or_default(),
        path: words.next().unwrap_or_default(),
        headers,
        body: String::from_utf8_lossy(&body).into_owned(),
    }))
}

impl Shelf {
    /// The demo's events, in the week of the Friday its invitation is for and the next.
    fn stocked(now: &ZonedDateTime) -> Self {
        let mut shelf = Self::default();
        let monday = friday(now) - 4.days();
        for sketch in &EVENTS {
            let (calendar, id) = sketch.id;
            let text = sketch.text(monday);
            shelf.put(format!("{HOME}{calendar}/{id}.ics"), text);
        }
        for (id, title, days, more) in TASKS {
            let due = days.map(|days| now.date() + days.days());
            shelf.put(format!("{HOME}tasks/{id}.ics"), task(id, title, due, more));
        }
        shelf
    }

    /// Keeps `text` at `path` as a new version, answering the version.
    fn put(&mut self, path: String, text: String) -> u64 {
        self.version += 1;
        let etag = self.version;
        self.events.insert(path, Kept { etag, text });
        etag
    }

    /// Answers `asked`.
    fn answer(&mut self, asked: &Asked) -> Said {
        let signed_in = asked.headers.get("authorization");
        if signed_in.is_none_or(|given| given != SIGNED_IN) {
            let challenge = "WWW-Authenticate: Basic realm=\"demo\"\r\n".to_owned();
            return ("401 Unauthorized", challenge, String::new());
        }
        match asked.method.as_str() {
            "PROPFIND" => (MULTISTATUS, String::new(), found(&asked.path)),
            "REPORT" => (MULTISTATUS, String::new(), self.report(&asked.path)),
            "GET" => self.get(&asked.path),
            "PUT" | "DELETE" => self.write(asked),
            _ => ("405 Method Not Allowed", String::new(), String::new()),
        }
    }

    /// Every event under `path`. Which of them overlap the time asked for is left to the client,
    /// which has to work out repeating ones anyway.
    fn report(&self, path: &str) -> String {
        let events = self.events.iter();
        let events = events.filter(|(at, _)| at.starts_with(path));
        let rows = events.map(|(at, kept)| {
            let text = escaped(&kept.text);
            let etag = kept.etag;
            row(
                at,
                &format!(
                    "<D:getetag>\"{etag}\"</D:getetag><C:calendar-data>{text}</C:calendar-data>"
                ),
            )
        });
        multistatus(&rows.collect::<String>())
    }

    /// The event at `path`.
    fn get(&self, path: &str) -> Said {
        match self.events.get(path) {
            Some(kept) => ("200 OK", tagged(kept.etag), kept.text.clone()),
            None => ("404 Not Found", String::new(), String::new()),
        }
    }

    /// Writes or deletes the event at a path, if it is the version the request names.
    fn write(&mut self, asked: &Asked) -> Said {
        let held = self.events.get(&asked.path).map(|kept| kept.etag);
        let named = asked.headers.get("if-match");
        let agrees = named.is_none_or(|named| {
            held.is_some_and(|etag| named.trim_matches('"') == etag.to_string())
        });
        let taken = asked.headers.contains_key("if-none-match") && held.is_some();
        if !agrees || taken {
            return ("412 Precondition Failed", String::new(), String::new());
        }
        if asked.method == "DELETE" {
            let gone = self.events.remove(&asked.path);
            let status = gone.map_or("404 Not Found", |_| "204 No Content");
            return (status, String::new(), String::new());
        }
        let etag = self.put(asked.path.clone(), asked.body.clone());
        ("201 Created", tagged(etag), String::new())
    }
}

/// The status of an answer about several things.
const MULTISTATUS: &str = "207 Multi-Status";

/// The header naming a version.
fn tagged(etag: u64) -> String {
    format!("ETag: \"{etag}\"\r\n")
}

/// What there is at `path`: the calendars, or where to look for them.
fn found(path: &str) -> String {
    if !path.starts_with(HOME) {
        let props = format!(
            "<D:current-user-principal><D:href>/me/</D:href></D:current-user-principal>\
             <C:calendar-home-set><D:href>{HOME}</D:href></C:calendar-home-set>"
        );
        return multistatus(&row(path, &props));
    }
    let calendars = CALENDARS.iter().map(|(id, name, holds)| {
        let props = format!(
            "<D:resourcetype><D:collection/><C:calendar/></D:resourcetype>\
             <D:displayname>{name}</D:displayname>\
             <C:supported-calendar-component-set><C:comp name=\"{holds}\"/></C:supported-calendar-component-set>"
        );
        row(&format!("{HOME}{id}/"), &props)
    });
    multistatus(&calendars.collect::<String>())
}

/// An answer made of `rows`.
fn multistatus(rows: &str) -> String {
    format!(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?><D:multistatus {SPACES}>{rows}</D:multistatus>"
    )
}

/// What an answer says about `path`.
fn row(path: &str, props: &str) -> String {
    format!(
        "<D:response><D:href>{path}</D:href><D:propstat><D:prop>{props}</D:prop>\
         <D:status>HTTP/1.1 200 OK</D:status></D:propstat></D:response>"
    )
}

/// `text` inside XML. A lone carriage return would be read as a line feed.
fn escaped(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('\r', "&#13;")
}

impl Sketch {
    /// The event as iCalendar text, in the week that starts on `monday`.
    fn text(&self, monday: Date) -> String {
        let (title, place) = self.what;
        let lines = [
            "BEGIN:VCALENDAR",
            "VERSION:2.0",
            "PRODID:-//nitidus//demo//EN",
            "BEGIN:VEVENT",
            &format!("UID:{}@nitidus.test", self.id.1),
            "DTSTAMP:20200101T000000Z",
            &self.times(monday),
            &format!("SUMMARY:{title}"),
            &format!("LOCATION:{place}"),
            self.more,
            "END:VEVENT",
            "END:VCALENDAR\r\n",
        ];
        let lines = lines.into_iter().filter(|line| !line.is_empty());
        lines.collect::<Vec<_>>().join("\r\n")
    }

    /// The lines that say when it is.
    fn times(&self, monday: Date) -> String {
        let (hour, minute) = self.at;
        let start = (monday + self.day.days()).at(hour, minute, 0, 0);
        if self.minutes == 0 {
            return format!("DTSTART;VALUE=DATE:{}", start.strftime("%Y%m%d"));
        }
        let end = start + self.minutes.minutes();
        let time = |time: DateTime| time.strftime("%Y%m%dT%H%M%S").to_string();
        format!("DTSTART:{}\r\nDTEND:{}", time(start), time(end))
    }
}
