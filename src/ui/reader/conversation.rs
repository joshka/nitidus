//! A whole conversation, oldest first, each message without what it quotes.

use ratatui::prelude::*;

use super::body::{body_lines, reflow};
use super::links;
use crate::mail::{Message, MessageRef};
use crate::ui::{dates, theme};

/// One message of a conversation.
pub struct Turn {
    /// Who wrote it.
    pub sender: String,

    /// Where it is.
    pub place: MessageRef,

    /// The message, `None` until it is read.
    pub message: Option<Message>,

    /// Whether it is the message selected in the list.
    pub selected: bool,
}

/// The conversation as lines, and the line the selected message starts on.
pub fn lines(turns: &[Turn], width: u16) -> (Vec<Line<'static>>, usize) {
    let mut lines = Vec::new();
    let mut start = 0;
    for turn in turns {
        if turn.selected {
            start = lines.len();
        }
        lines.push(heading(turn));
        lines.push(Line::default());
        lines.extend(words(turn, width));
        lines.push(Line::default());
    }
    (lines, start)
}

/// Who wrote a message and when.
fn heading(turn: &Turn) -> Line<'static> {
    let t = theme();
    let (mark, color) = if turn.selected {
        ("▌ ", t.accent)
    } else {
        ("", t.fg)
    };
    Line::from(vec![
        Span::styled(mark, Style::new().fg(t.accent)),
        Span::styled(
            turn.sender.clone(),
            Style::new().fg(color).add_modifier(Modifier::BOLD),
        ),
        Span::styled(format!("   {}", sent(turn)), Style::new().fg(t.dim)),
    ])
}

/// When a message was sent, blank until it is read.
pub fn sent(turn: &Turn) -> String {
    let headers = turn.message.as_ref().map(|message| &message.headers);
    headers
        .and_then(|headers| headers.date.as_deref())
        .map_or_default(dates::long)
}

/// What a message adds to the conversation.
pub fn words(turn: &Turn, width: u16) -> Vec<Line<'static>> {
    let Some(message) = &turn.message else {
        let waiting = Style::new().fg(theme().dim);
        return vec![Line::styled("Loading…", waiting)];
    };
    let body = message.body(usize::from(width));
    let links = if turn.selected {
        message.links()
    } else {
        Vec::new()
    };
    let text = links::mark(own_words(&body), &links);
    body_lines(&reflow(&text))
        .into_iter()
        .map(links::styled)
        .collect()
}

/// `body` up to the quote or signature it ends with, and the line introducing the quote.
pub fn own_words(body: &str) -> &str {
    let signed = body.rfind("\n-- \n").unwrap_or(body.len());
    let mut end = signed;
    let mut in_quote = false;
    for line in body[..signed].split_inclusive('\n').rev() {
        let start = end - line.len();
        let text = line.trim();
        let introduces = in_quote && (text.ends_with(':') || text.starts_with("On "));
        if text.starts_with('>') {
            in_quote = true;
        } else if !text.is_empty() && !introduces {
            break;
        }
        end = start;
    }
    let words = &body[..end];
    if words.trim().is_empty() { body } else { words }
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    #[rstest]
    #[case::quote_below("Yes.\n\nOn Monday Ada wrote:\n> Shall we?\n> Ada\n", "Yes.\n")]
    #[case::signature("Yes.\n-- \nAda\n", "Yes.")]
    #[case::signature_below_the_quote("Yes.\n> Shall we?\n\n-- \nRae\n", "Yes.\n")]
    #[case::answers_between_quotes_stay("> One?\nYes.\n", "> One?\nYes.\n")]
    #[case::nothing_but_a_quote("> One?\n", "> One?\n")]
    #[case::no_quote("Hello\n", "Hello\n")]
    fn only_what_a_message_adds_is_kept(#[case] body: &str, #[case] kept: &str) {
        assert_eq!(own_words(body), kept);
    }
}
