//! Envelopes: the listing row of a message, its flags, and the page it came in.

use std::collections::BTreeSet;
use std::fmt;

use jiff::Timestamp;
use serde::{Deserialize, Deserializer, Serialize};

use super::receipt::ItemError;

/// How many envelopes a page asks for.
pub const PAGE_SIZE: usize = 50;

/// How many a page asks for when the whole mailbox is wanted.
const BIG_PAGE_SIZE: usize = 200;

/// One page of a mailbox listing or search, as `envelope list|search` prints it.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EnvelopePage {
    /// The envelopes of the page, in the backend's order.
    pub envelopes: Vec<Envelope>,

    /// The cursor of the next page, `None` once the listing is complete.
    pub next_page: Option<String>,

    /// How many messages the mailbox holds, when the backend says.
    #[serde(default)]
    pub total: Option<usize>,

    /// Messages of the page the backend could not list.
    #[serde(default)]
    pub errors: Vec<ItemError>,
}

/// What to list: a mailbox, an optional search over it, and which page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PageQuery {
    /// The mailbox id.
    pub mailbox: String,

    /// A query in the pimdir search language (`from:ada is:unread`), `None` for a plain listing.
    pub search: Option<String>,

    /// The page, the first being 1.
    pub page: usize,

    /// Envelopes per page.
    pub size: usize,
}

impl PageQuery {
    /// The first page of `mailbox`, searched by `search` when given.
    pub fn first(mailbox: String, search: Option<String>) -> Self {
        Self {
            mailbox,
            search,
            page: 1,
            size: PAGE_SIZE,
        }
    }

    /// The first of the pages listing the whole of `mailbox`.
    pub fn whole(mailbox: String) -> Self {
        Self {
            size: BIG_PAGE_SIZE,
            ..Self::first(mailbox, None)
        }
    }

    /// The same listing at another page.
    pub fn at_page(&self, page: usize) -> Self {
        Self {
            page,
            ..self.clone()
        }
    }

    /// Whether `other` lists the same mailbox with the same search, whatever the page.
    pub fn same_listing(&self, other: &Self) -> bool {
        self.mailbox == other.mailbox && self.search == other.search
    }
}

/// A message's listing row.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Envelope {
    /// The id commands name the message by.
    pub id: String,

    /// The flags set on the message.
    #[serde(default)]
    pub flags: BTreeSet<Flag>,

    /// The decoded `Subject:`, `None` when the message has none.
    #[serde(default)]
    pub subject: Option<String>,

    /// The senders.
    #[serde(default)]
    pub from: Vec<Address>,

    /// The primary recipients.
    #[serde(default)]
    pub to: Vec<Address>,

    /// The `Date:` header, `None` when missing, unparsable or out of range.
    #[serde(default, deserialize_with = "date_or_none")]
    pub date: Option<Timestamp>,

    /// The bytes of the whole message, `None` when the backend can't tell.
    #[serde(default)]
    pub size: Option<u64>,

    /// Whether the message carries an attachment, `None` when the backend can't tell.
    #[serde(default)]
    pub has_attachment: Option<bool>,

    /// The normalised `Message-ID:`, which replies point at.
    #[serde(default)]
    pub message_id: Option<String>,

    /// The `In-Reply-To:` ids, which thread a reply under its parent.
    #[serde(default)]
    pub in_reply_to: Vec<String>,
}

/// The flag nitidus lays on a message hidden until later. No backend sees it.
pub const HIDDEN: &str = "nitidus-hidden";

/// The flag nitidus lays on a message that was hidden and is back.
pub const RETURNED: &str = "nitidus-returned";

impl Envelope {
    /// Adds a flag of nitidus's own to this copy.
    pub fn mark(&mut self, name: &str) {
        self.flags.insert(Flag {
            raw: name.to_owned(),
            iana: None,
        });
    }

    /// Whether the message carries `keyword`.
    pub fn has(&self, keyword: Keyword) -> bool {
        self.flags.iter().any(|flag| flag.is(keyword))
    }

    /// Whether the message carries the flag a search names, by its raw spelling (`\\Seen`) or, for
    /// a custom keyword, as is.
    pub fn has_flag(&self, name: &str) -> bool {
        let keyword = name.trim_start_matches(['\\', '$']);
        self.flags.iter().any(|flag| {
            let iana = flag.iana.as_deref().unwrap_or(&flag.raw);
            iana.trim_start_matches(['\\', '$'])
                .eq_ignore_ascii_case(keyword)
        })
    }

    /// Sets or clears `keyword` locally, ahead of the backend confirming it.
    pub fn apply(&mut self, keyword: Keyword, change: FlagChange) {
        self.flags.retain(|flag| !flag.is(keyword));
        if change == FlagChange::Add {
            self.flags.insert(Flag::from(keyword));
        }
    }

    /// The first sender's display name, or a placeholder.
    pub fn sender(&self) -> &str {
        self.from.first().map_or("(unknown)", Address::display_name)
    }

    /// The subject, or a placeholder.
    pub fn subject_or_placeholder(&self) -> &str {
        self.subject.as_deref().unwrap_or("(no subject)")
    }
}

/// Reads a date, or `None` for one [`Timestamp`] can't hold. Himalaya passes on whatever year the
/// sender wrote, and failing on it would lose the whole page.
fn date_or_none<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<Timestamp>, D::Error> {
    let raw = Option::<String>::deserialize(deserializer)?;
    Ok(raw.and_then(|raw| raw.parse().ok()))
}

/// A flag as the backend spells it, with the IANA keyword it stands for.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq, PartialOrd, Ord)]
pub struct Flag {
    /// The backend's spelling (`\Seen`, a Maildir letter).
    pub raw: String,

    /// The IANA keyword (`seen`, `flagged`), `None` for a custom keyword.
    pub iana: Option<String>,
}

impl Flag {
    /// Whether it stands for `keyword`. Himalaya prints some only as the server spells them.
    fn is(&self, keyword: Keyword) -> bool {
        self.iana.as_deref() == Some(keyword.name())
            || keyword
                .raw_name()
                .is_some_and(|name| self.raw.eq_ignore_ascii_case(name))
    }
}

impl From<Keyword> for Flag {
    fn from(keyword: Keyword) -> Self {
        Self {
            raw: keyword.name().into(),
            iana: Some(keyword.name().into()),
        }
    }
}

/// The keywords nitidus reads and sets.
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub enum Keyword {
    /// The message has been read.
    Seen,

    /// The message is marked for attention.
    Flagged,

    /// The message has been replied to.
    Answered,

    /// Someone said the message is spam, which servers learn from.
    Junk,

    /// Someone said the message isn't spam.
    NotJunk,

    /// Nobody wants to hear more of the message's conversation.
    Muted,

    /// Someone wants to hear of everything in the message's conversation.
    Followed,
}

impl Keyword {
    /// The name Himalaya prints, and takes (`flag add -f seen`) for those without a
    /// [`Self::raw_name`].
    pub fn name(self) -> &'static str {
        match self {
            Self::Seen => "seen",
            Self::Flagged => "flagged",
            Self::Answered => "answered",
            Self::Junk => "junk",
            Self::NotJunk => "not-junk",
            Self::Muted => "muted",
            Self::Followed => "followed",
        }
    }

    /// The server's own name, of a keyword Himalaya's `flag` command doesn't know.
    pub fn raw_name(self) -> Option<&'static str> {
        match self {
            Self::NotJunk => Some("$notjunk"),
            Self::Muted => Some("$muted"),
            Self::Followed => Some("$followed"),
            Self::Seen | Self::Flagged | Self::Answered | Self::Junk => None,
        }
    }
}

/// Whether a flag command sets or clears its keyword.
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub enum FlagChange {
    /// Set the keyword.
    Add,

    /// Clear the keyword.
    Remove,
}

impl FlagChange {
    /// The change that takes this one back.
    pub fn opposite(self) -> Self {
        match self {
            Self::Add => Self::Remove,
            Self::Remove => Self::Add,
        }
    }

    /// The `flag` subcommand for this change.
    pub fn verb(self) -> &'static str {
        match self {
            Self::Add => "add",
            Self::Remove => "remove",
        }
    }
}

/// An email address with an optional display name.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct Address {
    /// The display name, `None` when absent.
    pub name: Option<String>,

    /// The address itself.
    pub email: String,
}

impl Address {
    /// The display name when there is one, else the address.
    pub fn display_name(&self) -> &str {
        self.name
            .as_deref()
            .filter(|name| !name.is_empty())
            .unwrap_or(&self.email)
    }

    /// The address as a header holds it, a name with special characters in quotes.
    pub fn written(&self) -> String {
        let special = |c: char| "()<>[]:;@\\,.\"".contains(c);
        match self.name.as_deref() {
            Some(name) if name.contains(special) => {
                let name = name.replace('\\', "\\\\").replace('"', "\\\"");
                format!("\"{name}\" <{}>", self.email)
            }
            Some(_) | None => self.to_string(),
        }
    }
}

/// The address alone in `written`, which may put a name before it.
pub fn email_of(written: &str) -> &str {
    let angled = written.rsplit_once('<').map(|(_, rest)| rest);
    angled
        .and_then(|rest| rest.split('>').next())
        .unwrap_or(written)
        .trim()
}

impl fmt::Display for Address {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.name {
            Some(name) if !name.is_empty() => write!(f, "{name} <{}>", self.email),
            _ => f.write_str(&self.email),
        }
    }
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;
    use crate::mail::fixtures::envelope;

    #[test]
    fn a_keyword_is_set_and_cleared_locally() {
        let mut envelope = envelope("1", "Ada", "Hi", 3, &["seen"]);

        envelope.apply(Keyword::Flagged, FlagChange::Add);
        envelope.apply(Keyword::Seen, FlagChange::Remove);

        assert_eq!(
            (envelope.has(Keyword::Flagged), envelope.has(Keyword::Seen)),
            (true, false)
        );
    }

    #[test]
    fn missing_sender_and_subject_read_as_placeholders() {
        let envelope: Envelope =
            serde_json::from_value(serde_json::json!({ "id": "1" })).expect("an envelope");

        assert_eq!(
            (envelope.sender(), envelope.subject_or_placeholder()),
            ("(unknown)", "(no subject)")
        );
    }

    #[rstest]
    #[case::utc("2020-01-03T12:00:00Z", Some("2020-01-03T12:00:00Z"))]
    #[case::offset("2020-01-03T12:00:00.5+05:30", Some("2020-01-03T06:30:00.5Z"))]
    #[case::unknown_offset("2020-01-03T12:00:00-00:00", Some("2020-01-03T12:00:00Z"))]
    #[case::past_the_last_timestamp("9999-12-31T23:59:59Z", None)]
    #[case::five_digit_year("+12020-01-03T12:00:00Z", None)]
    fn a_date_is_read_or_dropped_without_failing_the_envelope(
        #[case] raw: &str,
        #[case] date: Option<&str>,
    ) {
        let json = serde_json::json!({ "id": "1", "date": raw });

        let envelope: Envelope = serde_json::from_value(json).expect("an envelope");

        assert_eq!(envelope.date.map(|date| date.to_string()).as_deref(), date);
    }

    #[rstest]
    #[case::named(Some("Ada"), "Ada <ada@x.test>", "Ada")]
    #[case::unnamed(None, "ada@x.test", "ada@x.test")]
    #[case::blank_name(Some(""), "ada@x.test", "ada@x.test")]
    fn an_address_shows_its_name_when_it_has_one(
        #[case] name: Option<&str>,
        #[case] shown: &str,
        #[case] display: &str,
    ) {
        let address = Address {
            name: name.map(str::to_owned),
            email: "ada@x.test".into(),
        };

        assert_eq!(
            (address.to_string().as_str(), address.display_name()),
            (shown, display)
        );
    }

    #[test]
    fn pages_of_one_listing_are_the_same_listing() {
        let first = PageQuery::first("INBOX".into(), Some("from:ada".into()));
        let other = PageQuery::first("INBOX".into(), None);

        assert_eq!(
            (
                first.same_listing(&first.at_page(3)),
                first.same_listing(&other)
            ),
            (true, false)
        );
    }
}
