//! Writing the demo's messages as Maildir files.

use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use jiff::civil::{Date, DateTime, Weekday};
use jiff::{SignedDuration, ToSpan as _, ZonedDateTime};

use super::messages::{Account, Event, FILLER_BODY, FILLER_COUNT, FILLER_SENDERS, Fake, MESSAGES};
use super::{ME, art};

/// The folders every account has; `""` is the inbox.
const FOLDERS: [&str; 6] = ["", "Archive", "Drafts", "Sent", "Spam", "Trash"];

/// The work account's address.
const WORK: (&str, &str) = ("Rae Field", "rae@work.test");

/// Who the demo's own sent mail and drafts are addressed to.
const CORRESPONDENT: (&str, &str) = ("Grace Hopper", "grace@cobol.test");

/// Minutes between consecutive messages written, so none share a date.
const MINUTES_APART: i64 = 7;

/// The RFC 5322 date format of a `Date:` header.
const DATE_FORMAT: &str = "%a, %-d %b %Y %H:%M:%S %z";

/// A tiny PDF, base64, attached where a message names an attachment.
const PDF: &str = "JVBERi0xLjQKJcOkw7zDtsOfCg==";

/// Where a message says its images on the web are; the demo's own server is put in its place.
const WEB: &str = "https://images.digest.test";

/// How a message's HTML names the chart sent along with it.
const CHART: &str = "cid:chart@digest.test";

/// The Maildir roots of the demo's accounts.
pub struct Accounts {
    /// The personal account's root.
    personal: PathBuf,

    /// The work account's root.
    work: PathBuf,
}

impl Accounts {
    /// The personal account's root, which the SMTP sink delivers to.
    pub fn personal(&self) -> &Path {
        &self.personal
    }

    /// Each account's config name and root.
    pub fn named(&self) -> [(&'static str, &Path); 2] {
        [("demo", &self.personal), ("work", &self.work)]
    }

    /// The root of `account`.
    fn root(&self, account: Account) -> &Path {
        match account {
            Account::Personal => &self.personal,
            Account::Work => &self.work,
        }
    }
}

/// A message ready to write: a [`Fake`], its subject (which filler messages number), and its
/// position, which spaces dates and names files.
struct Letter<'a> {
    /// The message.
    fake: &'a Fake,

    /// The subject to write.
    subject: String,

    /// Its position among all the messages written.
    index: usize,
}

/// Writes every demo message into Maildir folders under `dir`, dated relative to `now`. The images
/// they point to are at the localhost port `web`.
pub fn write_accounts(dir: &Path, now: &ZonedDateTime, web: u16) -> Result<Accounts> {
    let accounts = Accounts {
        personal: dir.join("mail"),
        work: dir.join("work"),
    };
    for (_, root) in accounts.named() {
        create_folders(root)?;
    }
    let filler = filler();
    let fakes = MESSAGES.iter().chain(&filler);
    for (index, fake) in fakes.enumerate() {
        let letter = Letter {
            fake,
            subject: subject(fake, index),
            index,
        };
        write_letter(accounts.root(fake.account), &letter, now, web)?;
    }
    Ok(accounts)
}

/// The inbox and its sibling folders, each with `cur`, `new` and `tmp`.
fn create_folders(root: &Path) -> Result<()> {
    for folder in FOLDERS {
        for sub in ["cur", "new", "tmp"] {
            let path = root.join(folder).join(sub);
            fs::create_dir_all(&path).with_context(|| format!("create {}", path.display()))?;
        }
    }
    Ok(())
}

/// Older read mail spread over the last few months, about one a day.
fn filler() -> Vec<Fake> {
    let older = |n: usize| {
        let (name, email, _) = FILLER_SENDERS[n % FILLER_SENDERS.len()];
        let flags = if n % 17 == 3 { "FS" } else { "S" };
        let hours_ago = 24 * 9 + 31 * i64::try_from(n).unwrap_or_default();
        Fake {
            from: (name, email),
            hours_ago,
            flags,
            body: FILLER_BODY,
            ..Fake::DEFAULT
        }
    };
    (0..FILLER_COUNT).map(older).collect()
}

/// The subject to write: the message's own, or a filler subject numbered by `index`.
fn subject(fake: &Fake, index: usize) -> String {
    if !fake.subject.is_empty() {
        return fake.subject.to_owned();
    }
    let filler = index - MESSAGES.len();
    let (_, _, pattern) = FILLER_SENDERS[filler % FILLER_SENDERS.len()];
    pattern.replace("{n}", &(filler + 40).to_string())
}

/// Writes one message into its folder's `cur`, named with its flags.
fn write_letter(root: &Path, letter: &Letter<'_>, now: &ZonedDateTime, web: u16) -> Result<()> {
    let name = format!(
        "{}.{}.nitidus:2,{}",
        1_700_000_000 + letter.index,
        letter.index,
        letter.fake.flags
    );
    let path = root.join(letter.fake.folder).join("cur").join(name);
    let raw = render(letter, now)?.replace(WEB, &format!("http://127.0.0.1:{web}"));
    fs::write(&path, raw).with_context(|| format!("write {}", path.display()))
}

/// The RFC 5322 source of a letter.
fn render(letter: &Letter<'_>, now: &ZonedDateTime) -> Result<String> {
    let mut raw = headers(letter, now);
    if letter.fake.body.contains(CHART) {
        raw.push_str(&with_chart(&body(letter.fake, now))?);
    } else {
        raw.push_str(&body(letter.fake, now));
    }
    Ok(raw)
}

/// `body` and the chart its HTML shows, sent along with it.
fn with_chart(body: &str) -> Result<String> {
    let chart = STANDARD.encode(art::chart()?);
    let lines: Vec<&str> = chart
        .as_bytes()
        .chunks(76)
        .filter_map(|line| std::str::from_utf8(line).ok())
        .collect();
    let chart = lines.join("\r\n");
    Ok(format!(
        "Content-Type: multipart/related; boundary=\"r\"\r\n\r\n--r\r\n{body}--r\r\n\
         Content-Type: image/png\r\nContent-ID: <chart@digest.test>\r\n\
         Content-Disposition: inline; filename=\"readers.png\"\r\n\
         Content-Transfer-Encoding: base64\r\n\r\n{chart}\r\n--r--\r\n"
    ))
}

/// The header block, without the content headers.
fn headers(letter: &Letter<'_>, now: &ZonedDateTime) -> String {
    let fake = letter.fake;
    let to = recipient(fake);
    let mut lines = vec![
        format!("From: {} <{}>", fake.from.0, fake.from.1),
        format!("To: {} <{}>", to.0, to.1),
        format!("Subject: {}", letter.subject),
        format!("Date: {}", sent_at(letter, now).strftime(DATE_FORMAT)),
        format!("Message-ID: <{}@nitidus.test>", message_id(letter)),
        "MIME-Version: 1.0".to_owned(),
    ];
    if let Some(parent) = fake.reply_to {
        lines.push(format!("In-Reply-To: <{parent}@nitidus.test>"));
        lines.push(format!("References: <{parent}@nitidus.test>"));
    }
    if let Some(ways) = fake.unsubscribe {
        lines.push(format!("List-Unsubscribe: {ways}"));
    }
    format!("{}\r\n", lines.join("\r\n"))
}

/// When a letter was sent: its age, spaced a few minutes from its neighbours.
fn sent_at(letter: &Letter<'_>, now: &ZonedDateTime) -> ZonedDateTime {
    let index = i64::try_from(letter.index).unwrap_or_default();
    let age = SignedDuration::from_hours(letter.fake.hours_ago)
        + SignedDuration::from_mins(index * MINUTES_APART);
    now - age
}

/// The local part of a letter's `Message-ID`: its own, else one from its position.
fn message_id(letter: &Letter<'_>) -> String {
    letter
        .fake
        .id
        .map_or_else(|| format!("demo-{}", letter.index), str::to_owned)
}

/// Who a message is addressed to: the account holder, or a correspondent for what they wrote.
fn recipient(fake: &Fake) -> (&'static str, &'static str) {
    match (fake.folder, fake.account) {
        ("Sent" | "Drafts", _) => CORRESPONDENT,
        (_, Account::Work) => WORK,
        (_, Account::Personal) => ME,
    }
}

/// The content headers and body, multipart when the message has an attachment or an event.
fn body(fake: &Fake, now: &ZonedDateTime) -> String {
    let text = fake.body.replace('\n', "\r\n");
    let content_type = if fake.html { "text/html" } else { "text/plain" };
    let part = format!("Content-Type: {content_type}; charset=utf-8\r\n\r\n{text}\r\n");
    if let Some(event) = &fake.event {
        let calendar = calendar(event, recipient(fake), now);
        return format!(
            "Content-Type: multipart/alternative; boundary=\"b\"\r\n\r\n--b\r\n{part}--b\r\n\
             Content-Type: text/calendar; charset=utf-8; method=REQUEST\r\n\r\n{calendar}--b--\r\n"
        );
    }
    match fake.attachment {
        None => part,
        Some(name) => format!(
            "Content-Type: multipart/mixed; boundary=\"b\"\r\n\r\n--b\r\n{part}--b\r\n\
             Content-Type: application/pdf; name=\"{name}\"\r\n\
             Content-Disposition: attachment; filename=\"{name}\"\r\n\
             Content-Transfer-Encoding: base64\r\n\r\n{PDF}\r\n--b--\r\n"
        ),
    }
}

/// The calendar part inviting `to` to `event`.
fn calendar(event: &Event, to: (&str, &str), now: &ZonedDateTime) -> String {
    let start = friday(now).at(event.hour, 0, 0, 0);
    let time = |time: DateTime| time.strftime("%Y%m%dT%H%M%S").to_string();
    let lines = [
        "BEGIN:VCALENDAR".to_owned(),
        "VERSION:2.0".to_owned(),
        "PRODID:-//nitidus//demo//EN".to_owned(),
        "METHOD:REQUEST".to_owned(),
        "BEGIN:VEVENT".to_owned(),
        "UID:demo-event@nitidus.test".to_owned(),
        "DTSTAMP:20200101T000000Z".to_owned(),
        format!("DTSTART:{}", time(start)),
        format!("DTEND:{}", time(start + 1.hour())),
        format!("SUMMARY:{}", event.title),
        format!("LOCATION:{}", event.place),
        format!(
            "ORGANIZER;CN={}:mailto:{}",
            event.organizer.0, event.organizer.1
        ),
        format!("ATTENDEE;CN={};RSVP=TRUE:mailto:{}", to.0, to.1),
        "END:VEVENT".to_owned(),
        "END:VCALENDAR\r\n".to_owned(),
    ];
    lines.join("\r\n")
}

/// The Friday to come, or today when it is one.
pub fn friday(now: &ZonedDateTime) -> Date {
    let days = i64::from(now.weekday().until(Weekday::Friday));
    now.date() + days.days()
}

#[cfg(test)]
mod tests {
    use insta::assert_snapshot;
    use jiff::civil::date;
    use jiff::tz::TimeZone;

    use super::*;

    #[test]
    fn a_reply_is_written_with_threading_headers() {
        let fake = MESSAGES
            .iter()
            .find(|fake| fake.reply_to.is_some())
            .expect("a reply");
        let letter = Letter {
            fake,
            subject: fake.subject.to_owned(),
            index: 3,
        };
        let now = date(2020, 6, 15)
            .at(12, 0, 0, 0)
            .to_zoned_datetime(TimeZone::system())
            .expect("a fixed time");

        let raw = headers(&letter, &now).replace("\r\n", "\n");

        insta::with_settings!({ filters => vec![(r"Date: .*", "Date: [local]")] }, { assert_snapshot!(raw, @"
        From: Ken Thompson <ken@bell.test>
        To: Rae Field <rae@nitidus.test>
        Subject: Re: Why is the pointer syntax like that?
        Date: [local]
        Message-ID: <ptr-2@nitidus.test>
        MIME-Version: 1.0
        In-Reply-To: <ptr-1@nitidus.test>
        References: <ptr-1@nitidus.test>
        "); });
    }

    #[test]
    fn filler_is_numbered_after_the_messages() {
        assert_eq!(
            subject(&Fake::DEFAULT, MESSAGES.len()),
            "Announcing Rust 1.40"
        );
    }

    #[test]
    fn an_attachment_makes_the_body_multipart() {
        let fake = Fake {
            attachment: Some("a.pdf"),
            body: "hi",
            ..Fake::DEFAULT
        };

        let now = ZonedDateTime::now();

        let body = body(&fake, &now);

        assert!(
            body.starts_with("Content-Type: multipart/mixed")
                && body.contains("filename=\"a.pdf\""),
            "{body}"
        );
    }
}
