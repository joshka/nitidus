//! An HTML body as styled lines: what the page sets apart looks apart, and links are numbered.

use ratatui::prelude::*;

use super::body::{bars, heading_style, quote_depth, quote_style};
use super::links;
use super::pictures::{Row, Spot};
use crate::mail::{Look, Run};
use crate::ui::theme;

/// Columns kept free for the number after a link that ends a line.
const NUMBER_ROOM: u16 = 4;

/// The columns to lay a page out in, in a pane `width` wide.
pub fn room(width: u16) -> usize {
    usize::from(width.saturating_sub(NUMBER_ROOM))
}

/// `page` as styled lines, numbering each link by its place in `links`, with blank lines where its
/// images go. Each image is answered with the line it starts on.
pub fn lines(page: &[Row], links: &[String]) -> (Vec<Line<'static>>, Vec<(usize, Spot)>) {
    let mut text = Vec::new();
    let mut images = Vec::new();
    for (index, row) in page.iter().enumerate() {
        match row {
            Row::Words(line) => text.push(styled(line, words_after(&page[index + 1..]), links)),
            Row::Images(spots) => {
                images.extend(spots.iter().map(|&spot| (text.len(), spot)));
                text.extend((0..row.height()).map(|_| Line::default()));
            }
        }
    }
    (text, images)
}

/// The next line of text in `rows`, empty when there is none.
fn words_after(rows: &[Row]) -> &[Run] {
    let words = rows.iter().find_map(|row| match row {
        Row::Words(line) => Some(line.as_slice()),
        Row::Images(_) => None,
    });
    words.unwrap_or_default()
}

/// One line, followed by the line `after`, where a link may go on. A link has its number after its
/// last word.
fn styled(line: &[Run], after: &[Run], links: &[String]) -> Line<'static> {
    let mut line = line.to_vec();
    let (prefix, base) = line.first_mut().map_or_default(take_prefix);
    let mut spans = vec![prefix];
    for (index, run) in line.iter().enumerate() {
        let number = number(run, links);
        spans.extend(run_spans(run, base, links));
        let next = line.get(index + 1);
        let next = next.or_else(|| after.iter().find(|run| run.link.is_some()));
        let ends = next.is_none_or(|next| next.link != run.link);
        spans.extend(
            number
                .filter(|_| ends)
                .into_iter()
                .flat_map(links::number_spans),
        );
    }
    Line::from(spans)
}

/// The number a run's link opens by.
fn number(run: &Run, links: &[String]) -> Option<u32> {
    links::number_of(links, run.link.as_deref()?)
}

/// Takes the quote, heading or list mark off the start of a line, answering what to draw in its
/// place and the style of the text after it.
fn take_prefix(first: &mut Run) -> (Span<'static>, Style) {
    let plain = Style::new().fg(theme().fg);
    if first.looks.contains(&Look::Code) {
        return (Span::default(), plain);
    }
    let text = std::mem::take(&mut first.text);
    let depth = quote_depth(&text);
    if depth > 0 {
        text.trim_start_matches(['>', ' '])
            .clone_into(&mut first.text);
        return (bars(depth), quote_style());
    }
    let unmarked = text.trim_start_matches('#');
    if let Some(heading) = unmarked.strip_prefix(' ').filter(|_| unmarked != text) {
        heading.clone_into(&mut first.text);
        return (Span::default(), heading_style());
    }
    let indent = text.len() - text.trim_start().len();
    if let Some(item) = text[indent..].strip_prefix("* ") {
        item.clone_into(&mut first.text);
        let bullet = format!("{}• ", &text[..indent]);
        return (Span::styled(bullet, Style::new().fg(theme().dim)), plain);
    }
    first.text = text;
    (Span::default(), plain)
}

/// A run over the line's `base` style, with any address written out in it shortened and numbered.
fn run_spans(run: &Run, base: Style, links: &[String]) -> Vec<Span<'static>> {
    let looks = run.looks.iter();
    let style = looks.fold(base, |style, &look| set_apart(style, look));
    if number(run, links).is_some() {
        return vec![Span::styled(run.text.clone(), links::link_style(style))];
    }
    let text = links::mark_urls(&run.text, links);
    links::style_span(Span::styled(text, style))
}

/// `style` with one way of being set apart added.
fn set_apart(style: Style, look: Look) -> Style {
    match look {
        Look::Bold => style.add_modifier(Modifier::BOLD),
        Look::Italic => style.add_modifier(Modifier::ITALIC),
        Look::Struck => style.add_modifier(Modifier::CROSSED_OUT),
        Look::Code => style.bg(theme().chip),
        Look::Image => style.fg(theme().dim).add_modifier(Modifier::ITALIC),
    }
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;
    use crate::mail::html_lines;

    /// `html` laid out 30 columns wide.
    fn rows(html: &str) -> Vec<Row> {
        let page = html_lines(html, 30, &[]).into_iter();
        page.map(Row::Words).collect()
    }

    /// `html` drawn 30 columns wide, as plain text.
    fn shown(html: &str) -> String {
        let links = ["https://a.test/?x=1&y=2".to_owned()];
        let (drawn, _) = lines(&rows(html), &links);
        let text: Vec<String> = drawn.iter().map(ToString::to_string).collect();
        text.join("\n")
    }

    #[rstest]
    #[case::heading("<h2>Title</h2>", "Title")]
    #[case::list("<ul><li>one</li><li>two</li></ul>", "• one\n• two")]
    #[case::quote("<blockquote><b>Ada</b> said</blockquote>", "┃ Ada said")]
    #[case::code("<pre># not a heading</pre>", "# not a heading")]
    #[case::link("<a href='https://a.test/?x=1&amp;y=2'>Shop</a> now", "Shop  1  now")]
    #[case::wrapped_link(
        "<a href='https://a.test/?x=1&amp;y=2'>one link that takes up more than a line</a>",
        "one link that takes up more\nthan a line  1 "
    )]
    #[case::written_out("At https://a.test/?x=1&amp;y=2", "At a.test/?x=1&y=2  1 ")]
    fn a_page_is_drawn_without_its_marks(#[case] html: &str, #[case] expected: &str) {
        assert_eq!(shown(html), expected);
    }

    #[test]
    fn strong_text_is_bold() {
        let (lines, _) = lines(&rows("A <b>claim</b>"), &[]);

        let bold = lines[0].spans.iter().find(|span| span.content == "claim");
        assert!(bold.is_some_and(|span| span.style.add_modifier.contains(Modifier::BOLD)));
    }
}
