//! Finding text in the message shown: every match is lit, and one at a time is scrolled to.

use ratatui::prelude::*;

use crate::ui::layout::cells;
use crate::ui::theme;

/// What is being looked for, and which match is shown.
pub struct Find {
    /// The text, lowercased.
    needle: String,

    /// The match shown, counted from 0 and wrapping past the last.
    at: usize,

    /// Whether the match still has to be scrolled to.
    moved: bool,
}

impl Find {
    /// Looks for `text`; the same text as `before` goes to its next match.
    pub fn new(text: &str, before: Option<&Self>) -> Self {
        let needle = text.to_lowercase();
        let at = before
            .filter(|before| before.needle == needle)
            .map_or(0, |before| before.at + 1);
        Self {
            needle,
            at,
            moved: true,
        }
    }

    /// The text looked for.
    pub fn text(&self) -> &str {
        &self.needle
    }

    /// Lights the matches in `lines` and scrolls `scroll` to the one shown, for text wrapped at
    /// `width`. Answers what to say about it.
    pub fn show(&mut self, lines: &mut [Line<'static>], width: u16, scroll: &mut u16) -> String {
        let found: Vec<usize> = lines
            .iter()
            .enumerate()
            .flat_map(|(index, line)| {
                let count = line
                    .to_string()
                    .to_lowercase()
                    .matches(&self.needle)
                    .count();
                std::iter::repeat_n(index, count)
            })
            .collect();
        if found.is_empty() {
            return format!("“{}” is not in this message", self.needle);
        }
        self.at %= found.len();
        if std::mem::take(&mut self.moved) {
            *scroll = rows_of(&lines[..found[self.at]], width).saturating_sub(3);
        }
        for line in lines.iter_mut() {
            *line = lit(std::mem::take(line), &self.needle);
        }
        let place = format!("{} of {}", self.at + 1, found.len());
        format!("“{}” {place} · ctrl-f enter for the next", self.needle)
    }
}

/// `line` with each match of `needle` lit. A match split between two styles is left alone.
fn lit(line: Line<'static>, needle: &str) -> Line<'static> {
    let style = line.style;
    let spans = line.spans.into_iter().flat_map(|span| {
        let lower = span.content.to_lowercase();
        if lower.len() != span.content.len() || !lower.contains(needle) {
            return vec![span];
        }
        let mut pieces = Vec::new();
        let mut rest = 0;
        for (at, _) in lower.match_indices(needle) {
            let end = at + needle.len();
            let piece = |range: std::ops::Range<usize>| span.content.get(range).map(str::to_owned);
            let (Some(before), Some(found)) = (piece(rest..at), piece(at..end)) else {
                return vec![span];
            };
            pieces.push(Span::styled(before, span.style));
            let light = Style::new().fg(theme().bg).bg(theme().flagged);
            pieces.push(Span::styled(found, light));
            rest = end;
        }
        let tail = span.content.get(rest..).unwrap_or_default().to_owned();
        pieces.push(Span::styled(tail, span.style));
        pieces
    });
    Line::from_iter(spans).style(style)
}

/// How many rows `lines` take wrapped at `width`.
pub fn rows_of(lines: &[Line<'_>], width: u16) -> u16 {
    cells(
        lines
            .iter()
            .map(|line| rows(&line.to_string(), width))
            .sum(),
    )
}

/// How many rows `text` takes wrapped by words at `width`.
fn rows(text: &str, width: u16) -> usize {
    let width = usize::from(width.max(1));
    let (mut rows, mut used) = (1, 0);
    for word in text.split_inclusive(' ') {
        let word = Line::raw(word.trim_end()).width();
        if used > 0 && used + word > width {
            rows += 1;
            used = 0;
        }
        rows += word.saturating_sub(1) / width;
        used += word % width + 1;
    }
    rows
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    /// Lines of plain text.
    fn lines(text: &[&str]) -> Vec<Line<'static>> {
        text.iter()
            .map(|line| Line::raw((*line).to_owned()))
            .collect()
    }

    #[test]
    fn asking_again_goes_to_the_next_match_and_wraps() {
        let text = ["An engine", "nothing", "The Engine, the engine"];
        let mut scroll = 0;
        let mut said = Vec::new();
        let mut find: Option<Find> = None;
        for _ in 0..4 {
            let mut next = Find::new("engine", find.as_ref());
            let says = next.show(&mut lines(&text), 40, &mut scroll);
            said.push(says.split(' ').nth(1).unwrap_or_default().to_owned());
            find = Some(next);
        }

        assert_eq!(said, ["1", "2", "3", "1"]);
    }

    #[test]
    fn a_match_far_down_is_scrolled_to() {
        let mut text = lines(&["one two three four five six"; 10]);
        text.push(Line::raw("here"));
        let mut scroll = 0;

        Find::new("here", None).show(&mut text, 10, &mut scroll);

        assert_eq!(scroll, 27, "ten lines of three rows, less three above it");
    }

    #[test]
    fn a_match_is_lit_whatever_its_case() {
        let line = lit(Line::raw("The Engine runs"), "engine");

        let pieces: Vec<&str> = line.spans.iter().map(|span| &*span.content).collect();
        assert_eq!(pieces, ["The ", "Engine", " runs"]);
    }

    #[rstest]
    #[case::fits("one two", 10, 1)]
    #[case::wraps("one two three", 8, 2)]
    #[case::a_word_longer_than_the_line("abcdefghijkl", 5, 3)]
    #[case::empty("", 5, 1)]
    fn rows_are_counted_as_words_wrap(#[case] text: &str, #[case] width: u16, #[case] n: usize) {
        assert_eq!(rows(text, width), n);
    }
}
