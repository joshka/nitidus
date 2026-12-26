//! Numbered links. Each link in a body is shown short, underlined, with a number beside it, and
//! that number opens it. HTML links lose the `[text][1]` footnotes `html2text` leaves behind.

use ratatui::prelude::*;

use crate::ui::theme;

/// The longest a bare URL is shown.
const MAX_URL: usize = 44;

/// Marks where a link starts, inside body text. A private-use character, which mail has no reason
/// to hold; any it does hold is taken out first.
const START: char = '\u{F0000}';

/// Marks where link 0 ends; link `n` ends with the `n`th character after it.
const END: u32 = 0xF_0001;

/// The most links numbered.
const MAX_LINKS: usize = 999;

/// `body` with each of `links` shortened and marked, for [`styled`] to draw.
pub fn mark(body: &str, links: &[String]) -> String {
    let clean = body.replace(is_marker, "");
    let (text, footnotes) = without_footnotes(&clean);
    let text = footnotes.iter().fold(text, |text, (label, url)| {
        mark_footnote(&text, label, number_of(links, url))
    });
    mark_urls(&text, links)
}

/// `text` with each of `links` written out in it shortened and marked.
pub fn mark_urls(text: &str, links: &[String]) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some((at, url)) = next_url(rest, links) {
        out.push_str(&rest[..at]);
        out.push_str(&marked(&shorten(url), number_of(links, url)));
        rest = &rest[at + url.len()..];
    }
    out.push_str(rest);
    out
}

/// `line` with marked links underlined and numbered.
pub fn styled(line: Line<'static>) -> Line<'static> {
    let style = line.style;
    let spans = line.spans.into_iter().flat_map(style_span);
    Line::from_iter(spans).style(style)
}

/// A span split at its links.
pub fn style_span(span: Span<'static>) -> Vec<Span<'static>> {
    if !span.content.contains(START) {
        return vec![span];
    }
    let link = link_style(span.style);
    let mut spans = Vec::new();
    for (index, piece) in span.content.split(START).enumerate() {
        let end = piece.char_indices().find(|&(_, c)| is_marker(c));
        match end.filter(|_| index > 0) {
            Some((at, marker)) => {
                spans.push(Span::styled(piece[..at].to_owned(), link));
                spans.extend(number_spans(u32::from(marker) - END));
                let after = piece[at + marker.len_utf8()..].to_owned();
                spans.push(Span::styled(after, span.style));
            }
            None => spans.push(Span::styled(piece.to_owned(), span.style)),
        }
    }
    spans
}

/// How a link's words look, where the text around them has `style`.
pub fn link_style(style: Style) -> Style {
    style.fg(theme().accent).add_modifier(Modifier::UNDERLINED)
}

/// The number a link opens by, set off from its words.
pub fn number_spans(number: u32) -> [Span<'static>; 2] {
    let t = theme();
    let style = Style::new().fg(t.unread).bg(t.chip);
    [Span::raw(" "), Span::styled(format!(" {number} "), style)]
}

/// Whether `c` is one of the characters links are marked with.
fn is_marker(c: char) -> bool {
    (u32::from(START)..=END + 999).contains(&u32::from(c))
}

/// `text` between link marks, or as it is when it has no number.
fn marked(text: &str, number: Option<u32>) -> String {
    let end = number.and_then(|number| char::from_u32(END + number));
    end.map_or_else(|| text.to_owned(), |end| format!("{START}{text}{end}"))
}

/// The number `url` opens by, counted from 1.
pub fn number_of(links: &[String], url: &str) -> Option<u32> {
    let index = links.iter().take(MAX_LINKS).position(|link| link == url)?;
    u32::try_from(index + 1).ok()
}

/// The first of `links` in `text`, with where it starts; the longest wins where two do.
fn next_url<'a>(text: &str, links: &'a [String]) -> Option<(usize, &'a str)> {
    let found = links
        .iter()
        .filter_map(|link| Some((text.find(link.as_str())?, link.as_str())));
    found.min_by_key(|&(at, link)| (at, std::cmp::Reverse(link.len())))
}

/// `body` without the `[1]: https://…` lines at its end, and those footnotes.
fn without_footnotes(body: &str) -> (String, Vec<(String, String)>) {
    let mut lines: Vec<&str> = body.lines().collect();
    let mut footnotes = Vec::new();
    while let Some(line) = lines.last() {
        match footnote(line) {
            Some(footnote) => footnotes.push(footnote),
            None if line.trim().is_empty() => {}
            None => break,
        }
        lines.pop();
    }
    (lines.join("\n"), footnotes)
}

/// The label and URL of a `[1]: https://…` line.
fn footnote(line: &str) -> Option<(String, String)> {
    let (label, url) = line.strip_prefix('[')?.split_once("]: ")?;
    let numeric = label.bytes().all(|b| b.is_ascii_digit());
    numeric.then(|| (label.to_owned(), url.trim().to_owned()))
}

/// `text` with every `[words][label]` marked as link `number`.
fn mark_footnote(text: &str, label: &str, number: Option<u32>) -> String {
    let reference = format!("][{label}]");
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find(&reference) {
        let (before, after) = (&rest[..at], &rest[at + reference.len()..]);
        match before.rfind('[') {
            Some(open) => {
                out.push_str(&before[..open]);
                out.push_str(&marked(&before[open + 1..], number));
            }
            None => out.push_str(&rest[..at + reference.len()]),
        }
        rest = after;
    }
    out.push_str(rest);
    out
}

/// `url` without its scheme, cut in the middle when long so its host and end both show.
fn shorten(url: &str) -> String {
    let bare = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))
        .or_else(|| url.strip_prefix("mailto:"))
        .unwrap_or(url)
        .trim_end_matches('/');
    let length = bare.chars().count();
    if length <= MAX_URL {
        return bare.to_owned();
    }
    let half = MAX_URL / 2;
    let start: String = bare.chars().take(half).collect();
    let end: String = bare.chars().skip(length - half + 1).collect();
    format!("{start}…{end}")
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    /// `body` marked and styled, as plain text.
    fn shown(body: &str, links: &[&str]) -> String {
        let links: Vec<String> = links.iter().map(|&link| link.to_owned()).collect();
        let text = mark(body, &links);
        let rows = text
            .lines()
            .map(|line| styled(Line::raw(line.to_owned())).to_string());
        rows.collect::<Vec<_>>().join("\n")
    }

    #[rstest]
    #[case::bare("See https://a.test/x now", &["https://a.test/x"], "See a.test/x  1  now")]
    #[case::one_inside_another("https://a.test/x https://a.test", &["https://a.test", "https://a.test/x"], "a.test/x  2  a.test  1 ")]
    #[case::html_footnote("[Read more][1]\n\n[1]: https://a.test", &["https://a.test"], "Read more  1 ")]
    #[case::not_a_link("[1] and [x][9]", &[], "[1] and [x][9]")]
    fn links_are_short_and_numbered(
        #[case] body: &str,
        #[case] links: &[&str],
        #[case] expected: &str,
    ) {
        assert_eq!(shown(body, links), expected);
    }

    #[test]
    fn a_long_url_keeps_its_host_and_its_end() {
        let url = format!("https://a.test/{}/unsubscribe", "x".repeat(80));

        let short = shorten(&url);

        assert_eq!(
            (
                short.starts_with("a.test/"),
                short.ends_with("/unsubscribe"),
                short.chars().count()
            ),
            (true, true, MAX_URL)
        );
    }
}
