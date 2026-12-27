//! A message as `message read` prints it: decoded headers, text, HTML and parts.

use serde::{Deserialize, Serialize};

use super::envelope::Address;
use super::image::{Image, Source};
use super::{Invitation, html};

/// The schemes the link picker offers.
const LINK_SCHEMES: [&str; 3] = ["https://", "http://", "mailto:"];

/// A message, read.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Message {
    /// The id the message was read by.
    pub id: String,

    /// The headers a reader acts on, decoded.
    pub headers: Headers,

    /// Every `text/plain` part joined, `None` when there is none.
    pub text: Option<String>,

    /// The first `text/html` part, `None` when there is none.
    pub html: Option<String>,

    /// Every leaf part, depth first.
    #[serde(default)]
    parts: Vec<Part>,

    /// The iCalendar text of its calendar part, read separately.
    #[serde(default)]
    pub calendar: Option<String>,
}

/// The decoded headers of a message.
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Headers {
    /// The senders.
    #[serde(default)]
    pub from: Vec<Address>,

    /// The primary recipients.
    #[serde(default)]
    pub to: Vec<Address>,

    /// The carbon-copy recipients.
    #[serde(default)]
    pub cc: Vec<Address>,

    /// The decoded subject.
    pub subject: Option<String>,

    /// The `Date:` header as written.
    pub date: Option<String>,

    /// The `Message-ID`, without angle brackets.
    #[serde(default)]
    pub message_id: Option<String>,

    /// The ids of `References`, oldest first.
    #[serde(default)]
    pub references: Vec<String>,

    /// The ids of `In-Reply-To`.
    #[serde(default)]
    pub in_reply_to: Vec<String>,

    /// Where the sender wants answers to go, empty for their own address.
    #[serde(default)]
    pub reply_to: Vec<Address>,

    /// The mailing list the message came through.
    #[serde(default)]
    pub list_id: Option<String>,

    /// Where the sender says a subscription is ended: `<url>` and `<mailto:>`, comma-separated.
    #[serde(default)]
    pub list_unsubscribe: Option<String>,
}

/// One leaf part; only attachments carry a file name.
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Part {
    /// The id a download takes.
    #[serde(default)]
    pub id: String,

    /// The decoded file name, `None` for an inline body part.
    #[serde(default)]
    pub filename: Option<String>,

    /// Its media type, lowercased.
    #[serde(default)]
    mime: String,

    /// What its HTML calls it by (`cid:`), when that needs it.
    #[serde(default, rename = "contentId")]
    content_id: Option<String>,
}

impl Message {
    /// The body as plain text: the text part, else the HTML laid out in `width` columns.
    pub fn body(&self, width: usize) -> String {
        if let Some(html) = self.page() {
            return html::plain(html, width);
        }
        self.text
            .as_deref()
            .map_or_default(|text| text.replace("\r\n", "\n"))
    }

    /// The HTML to read, when the message has no words in plain text.
    pub fn page(&self) -> Option<&str> {
        let worded = self
            .text
            .as_deref()
            .is_some_and(|text| !text.trim().is_empty());
        self.html.as_deref().filter(|_| !worded)
    }

    /// The file names of the attachments, in order.
    pub fn attachments(&self) -> impl Iterator<Item = &str> {
        self.parts
            .iter()
            .filter_map(|part| part.filename.as_deref())
    }

    /// Each attachment's name and the id a download takes.
    pub fn attachment_ids(&self) -> Vec<(String, String)> {
        let named = self
            .parts
            .iter()
            .filter_map(|part| Some((part.filename.clone()?, part.id.clone())));
        named.collect()
    }

    /// The id a download takes for the first calendar part.
    pub fn calendar_part(&self) -> Option<&str> {
        let mut parts = self.parts.iter();
        let part = parts.find(|part| part.mime == "text/calendar")?;
        Some(&part.id)
    }

    /// The images its HTML shows, in order.
    pub fn images(&self) -> Vec<Image> {
        let tags = self.html.as_deref().map_or_default(html::tags);
        tags.into_iter().map(|tag| self.image(tag)).collect()
    }

    /// The image `tag` asks for. One that is sent along takes its file name where it has no words.
    fn image(&self, tag: html::Tag) -> Image {
        let mut source = Source::of(&tag.address);
        let mut words = tag.words;
        if let Source::Embedded { content_id, part } = &mut source {
            let mut parts = self.parts.iter();
            let named = parts.find(|part| part.content_id.as_ref() == Some(content_id));
            *part = named.map(|named| named.id.clone());
            let file = named.and_then(|named| named.filename.clone());
            if words.trim().is_empty() {
                words = file.unwrap_or_else(|| "image".to_owned());
            }
        }
        Image {
            source,
            words,
            width: tag.width,
            height: tag.height,
        }
    }

    /// The event the message invites to, changes or calls off.
    pub fn invitation(&self) -> Option<Invitation> {
        Invitation::read(self.calendar.as_deref()?)
    }

    /// Where the sender says a subscription is ended, a page before an address.
    pub fn unsubscribe_link(&self) -> Option<String> {
        let header = self.headers.list_unsubscribe.as_deref()?;
        let mut links: Vec<&str> = header
            .split(',')
            .map(|link| link.trim().trim_matches(['<', '>']))
            .collect();
        links.sort_by_key(|link| !link.starts_with("https://"));
        let known = |link: &&str| link.starts_with("https://") || link.starts_with("mailto:");
        links.into_iter().find(known).map(str::to_owned)
    }

    /// Every http(s) and mailto link in the text and HTML parts, in order, without repeats.
    pub fn links(&self) -> Vec<String> {
        let text = self.text.as_deref().unwrap_or_default();
        let (linked, words) = self.html.as_deref().map_or_default(html::links);
        let known = |link: &String| LINK_SCHEMES.iter().any(|scheme| link.starts_with(scheme));
        let mut links: Vec<String> = Vec::new();
        let written = written_links(text);
        let linked = linked.into_iter().filter(known);
        for link in written.chain(linked).chain(written_links(&words)) {
            if !links.contains(&link) {
                links.push(link);
            }
        }
        links
    }
}

/// The links written out in `text`, by scheme.
fn written_links(text: &str) -> impl Iterator<Item = String> {
    LINK_SCHEMES.iter().flat_map(move |scheme| {
        text.match_indices(scheme)
            .map(|(at, _)| link_at(&text[at..]))
    })
}

/// The link at the start of `tail`, up to whitespace or a closing delimiter, minus trailing
/// punctuation.
fn link_at(tail: &str) -> String {
    let end = tail.find(ends_link).unwrap_or(tail.len());
    tail[..end].trim_end_matches(['.', ',', ';']).to_owned()
}

/// Whether `c` ends a link written in prose or in an HTML attribute.
fn ends_link(c: char) -> bool {
    c.is_whitespace() || matches!(c, '"' | '\'' | '<' | '>' | ')' | ']')
}

#[cfg(test)]
mod tests {
    use super::*;

    fn message(text: &str, html: &str) -> Message {
        let json = serde_json::json!({ "id": "1", "headers": {}, "text": text, "html": html });
        serde_json::from_value(json).expect("a message")
    }

    #[test]
    fn the_text_part_wins_with_line_endings_made_plain() {
        let message = message("one\r\ntwo", "<p>ignored</p>");

        assert_eq!(message.body(80), "one\ntwo");
    }

    #[test]
    fn html_alone_is_rendered_as_text() {
        let json = serde_json::json!({ "id": "1", "headers": {}, "html": "<h1>Title</h1><p>Body text</p>" });
        let message: Message = serde_json::from_value(json).expect("a message");

        let body = message.body(40);

        assert!(
            body.contains("Title") && body.contains("Body text") && !body.contains("<p>"),
            "{body}"
        );
    }

    #[test]
    fn html_is_rendered_without_markdown_marks() {
        let json = serde_json::json!({ "id": "1", "headers": {}, "html": "<p>A <b>bold</b> <em>claim</em></p>" });
        let message: Message = serde_json::from_value(json).expect("a message");

        assert_eq!(message.body(40).trim(), "A bold claim");
    }

    #[test]
    fn a_page_ends_a_subscription_before_an_address_does() {
        let json = serde_json::json!({ "id": "1", "headers": { "listUnsubscribe": "<mailto:leave@x.test>, <https://x.test/leave>" } });
        let message: Message = serde_json::from_value(json).expect("a message");

        assert_eq!(
            message.unsubscribe_link().as_deref(),
            Some("https://x.test/leave")
        );
    }

    #[test]
    fn attachments_are_the_named_parts() {
        let json = serde_json::json!({ "id": "1", "headers": {}, "parts": [{ "filename": null }, { "filename": "a.pdf" }] });
        let message: Message = serde_json::from_value(json).expect("a message");

        assert_eq!(message.attachments().collect::<Vec<_>>(), ["a.pdf"]);
    }

    #[test]
    fn links_come_from_text_and_html_once_each() {
        let m = message(
            "See https://ratatui.rs. Or mail mailto:ada@x.test, please.",
            r#"<a href="https://ratatui.rs">ratatui</a>"#,
        );

        assert_eq!(m.links(), ["https://ratatui.rs", "mailto:ada@x.test"]);
    }

    #[test]
    fn html_links_are_where_they_lead_not_how_they_are_written() {
        let m = message(
            "",
            r#"<img src="https://a.test/logo.png"><a href="https://a.test/?x=1&amp;y=2">Shop</a>"#,
        );

        assert_eq!(m.links(), ["https://a.test/?x=1&y=2"]);
    }

    #[test]
    fn a_blank_text_part_gives_way_to_the_html() {
        assert_eq!(message(" \r\n", "<p>Hi</p>").body(40), "Hi");
    }
}
