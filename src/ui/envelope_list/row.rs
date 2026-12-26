//! One envelope's row, selection shown by background: sender and marks over the subject, or all on
//! one line when compact.

use ratatui::prelude::*;
use ratatui::widgets::Widget;

use super::Subjects;
use super::bundles::Summary;
use crate::mail::{Envelope, HIDDEN, Keyword, RETURNED};
use crate::ui::layout::{Emphasis, cells, line};
use crate::ui::subject::Subject;
use crate::ui::{dates, theme};

/// The deepest thread level indented; deeper replies line up with it.
const MAX_INDENT_DEPTH: u8 = 4;

/// The widest a compact row's sender column grows.
const MAX_SENDER_WIDTH: u16 = 24;

/// The width of the sender column across a wide list.
const COLUMN_SENDER_WIDTH: u16 = 22;

/// How one row is shown.
#[derive(Clone, Copy)]
pub struct RowState {
    /// How the selection sets it off.
    pub emphasis: Emphasis,

    /// Whether it is marked.
    pub marked: bool,

    /// Its thread depth.
    pub depth: u8,

    /// How its parts are laid out.
    pub shape: Shape,

    /// How the subject is shown.
    pub subjects: Subjects,
}

/// How a row's parts are laid out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shape {
    /// Sender and marks over the subject.
    TwoLines,

    /// Sender, subject and marks on one line.
    Compact,

    /// Fixed columns across a wide list: glyphs, date, sender, subject.
    Columns,
}

/// An envelope's row, drawn into `area` (two lines, or one when compact).
pub struct Row<'a> {
    /// The envelope.
    pub envelope: &'a Envelope,

    /// How it is shown.
    pub state: RowState,

    /// What it stands for, when it is a folded bundle.
    pub bundle: Option<Summary>,

    /// The mailbox it is in, when the list is drawn from several, and its labels.
    pub place: Option<String>,
}

impl Row<'_> {
    /// Whether the row is set off, by selection or mark, which brightens its text.
    fn lit(&self) -> bool {
        self.state.marked || self.state.emphasis != Emphasis::Plain
    }

    /// Whether the message is unread.
    fn unread(&self) -> bool {
        let folded = self.bundle.as_ref().is_some_and(|bundle| bundle.unread);
        folded || !self.envelope.has(Keyword::Seen)
    }
}

impl Widget for Row<'_> {
    fn render(self, area: Rect, buf: &mut Buffer) {
        buf.set_style(area, Style::new().bg(self.background()));
        self.draw_edge(area, buf);
        if self.state.shape == Shape::Columns {
            self.render_columns(area.inner(Margin::new(2, 0)), buf);
            return;
        }
        let text = indented(area, self.state.depth);
        let marks = Line::from(self.marks()).right_aligned();
        if self.state.shape == Shape::Compact {
            self.render_compact(line(text, 0), marks, buf);
            return;
        }
        Line::from(self.sender()).render(line(text, 0), buf);
        marks.render(line(text, 0), buf);
        let mut below = line(text, 1);
        below.x += 2;
        below.width = below.width.saturating_sub(2);
        self.render_subject(below, buf);
    }
}

impl Row<'_> {
    /// Sender, subject and marks on one line: the sender in a column a third of the width (at
    /// most [`MAX_SENDER_WIDTH`]), the subject cut short before the marks.
    fn render_compact(&self, area: Rect, marks: Line<'static>, buf: &mut Buffer) {
        let marks_width = u16::try_from(marks.width()).unwrap_or(u16::MAX);
        let sender_width = (area.width / 3).min(MAX_SENDER_WIDTH);
        let [sender, subject, date] = Layout::horizontal([
            Constraint::Length(sender_width),
            Constraint::Fill(1),
            Constraint::Length(marks_width),
        ])
        .spacing(1)
        .areas(area);
        Line::from(self.sender()).render(sender, buf);
        self.render_subject(subject, buf);
        marks.render(date, buf);
    }
}

impl Row<'_> {
    /// The background: the selection's, else the dimmer one for a mark.
    fn background(&self) -> Color {
        let emphasis = match (self.state.emphasis, self.state.marked) {
            (Emphasis::Plain, true) => Emphasis::Unfocused,
            (emphasis, _) => emphasis,
        };
        emphasis.background(theme().bg)
    }

    /// The one-cell edge: green for a mark, accent for the focused selection.
    fn draw_edge(&self, area: Rect, buf: &mut Buffer) {
        let t = theme();
        let color = match (self.state.marked, self.state.emphasis) {
            (true, _) => t.ok,
            (false, Emphasis::Focused) => t.accent,
            (false, Emphasis::Unfocused | Emphasis::Plain) => return,
        };
        for y in area.top()..area.bottom() {
            buf[(area.x, y)].set_symbol("▌").set_fg(color);
        }
    }

    /// The lead glyph and the sender, bold when unread.
    fn sender(&self) -> Vec<Span<'static>> {
        let t = theme();
        let weight = if self.unread() {
            Modifier::BOLD
        } else {
            Modifier::empty()
        };
        let color = if self.lit() || self.unread() {
            t.fg
        } else {
            t.dim
        };
        let style = Style::new().fg(color).add_modifier(weight);
        let mut spans = vec![
            self.lead(),
            Span::styled(self.envelope.sender().to_owned(), style),
        ];
        if let Some(bundle) = &self.bundle {
            let count = format!(" {} ", bundle.count);
            spans.push(Span::raw(" "));
            spans.push(Span::styled(count, Style::new().fg(t.unread).bg(t.chip)));
        }
        spans
    }

    /// Glyphs, date, sender and subject, each starting at the same column on every row.
    fn render_columns(&self, area: Rect, buf: &mut Buffer) {
        let [glyphs, date, sender, subject] = Layout::horizontal([
            Constraint::Length(8),
            Constraint::Length(10),
            Constraint::Length(COLUMN_SENDER_WIDTH),
            Constraint::Fill(1),
        ])
        .spacing(1)
        .areas(area);
        let mut marks = self.marks();
        let when = marks.pop();
        marks.insert(0, self.lead());
        Line::from(marks).render(glyphs, buf);
        Line::from_iter(when).render(date, buf);
        Line::from(self.sender().split_off(1)).render(sender, buf);
        let indent = u16::from(self.state.depth.min(MAX_INDENT_DEPTH)) * 2;
        let subject = Rect {
            x: subject.x + indent,
            width: subject.width.saturating_sub(indent),
            ..subject
        };
        self.render_subject(subject, buf);
    }

    /// The glyph before the sender: a mark, an unread dot, a reply arrow, or nothing.
    fn lead(&self) -> Span<'static> {
        let t = theme();
        if self.state.marked {
            Span::styled("✓ ", Style::new().fg(t.ok))
        } else if self.unread() {
            Span::styled("● ", Style::new().fg(t.unread))
        } else if self.state.depth > 0 {
            Span::styled(
                "↳ ",
                Style::new().fg(if self.lit() { t.dim } else { t.faint }),
            )
        } else {
            Span::raw("  ")
        }
    }

    /// The attachment, answered and flagged glyphs, then the date.
    fn marks(&self) -> Vec<Span<'static>> {
        let t = theme();
        let envelope = self.envelope;
        let glyphs = [
            (envelope.has_attachment == Some(true), "⎘ ", t.dim),
            (envelope.has(Keyword::Answered), "↩ ", t.dim),
            (envelope.has(Keyword::Flagged), "★ ", t.flagged),
            (envelope.has(Keyword::Muted), "⊘ ", t.dim),
            (is_put_off(envelope), "◷ ", t.unread),
        ];
        let shown = glyphs.into_iter().filter(|&(shown, _, _)| shown);
        let mut spans: Vec<Span<'static>> = shown
            .map(|(_, glyph, color)| Span::styled(glyph, Style::new().fg(color)))
            .collect();
        let date_color = if self.lit() {
            t.fg
        } else if self.unread() {
            t.unread
        } else {
            t.faint
        };
        spans.push(Span::styled(
            dates::short(envelope.date),
            Style::new().fg(date_color),
        ));
        spans
    }

    /// The subject, its pull request or issue number kept whole at the right edge.
    fn render_subject(&self, area: Rect, buf: &mut Buffer) {
        let area = self.render_place(area, buf);
        if let Some(bundle) = self.bundle.as_ref().filter(|b| !b.subjects.is_empty()) {
            self.render_bundled(&bundle.subjects, area, buf);
            return;
        }
        let whole = self.envelope.subject_or_placeholder();
        let subject = if self.state.subjects == Subjects::AsSent {
            Subject {
                text: whole,
                ..Subject::default()
            }
        } else {
            Subject::parse(whole)
        };
        let number = subject.number.unwrap_or_default();
        let [text, right] =
            Layout::horizontal([Constraint::Fill(1), Constraint::Length(cells(number.len()))])
                .spacing(u16::from(!number.is_empty()))
                .areas(area);
        Line::from(subject.spans(self.subject_style())).render(text, buf);
        Line::styled(number.to_owned(), Style::new().fg(theme().unread)).render(right, buf);
    }

    /// The mailbox the message is in and its labels, answering what is left.
    fn render_place(&self, area: Rect, buf: &mut Buffer) -> Rect {
        let Some(place) = &self.place else {
            return area;
        };
        let place = Line::styled(format!("{place}  "), Style::new().fg(theme().dim));
        let width = cells(place.width()).min(area.width / 2);
        let [name, rest] =
            Layout::horizontal([Constraint::Length(width), Constraint::Fill(1)]).areas(area);
        place.render(name, buf);
        rest
    }

    /// The subjects of a bundle one after another, each tidied.
    fn render_bundled(&self, subjects: &[String], area: Rect, buf: &mut Buffer) {
        let gap = Span::styled("  ·  ", Style::new().fg(theme().dim));
        let each = subjects
            .iter()
            .map(|subject| Subject::parse(subject).spans(self.subject_style()));
        let spans = itertools::Itertools::intersperse(each, vec![gap]).flatten();
        Line::from_iter(spans).render(area, buf);
    }

    /// The subject's style, bright when unread or set off.
    fn subject_style(&self) -> Style {
        let t = theme();
        let color = if self.lit() || self.unread() {
            t.fg
        } else {
            t.dim
        };
        Style::new().fg(color)
    }
}

/// Whether the message is hidden until later, or was and is back.
fn is_put_off(envelope: &Envelope) -> bool {
    envelope.has_flag(HIDDEN) || envelope.has_flag(RETURNED)
}

/// The text area, inset and indented by thread depth.
fn indented(area: Rect, depth: u8) -> Rect {
    let inner = area.inner(Margin::new(2, 0));
    let indent = u16::from(depth.min(MAX_INDENT_DEPTH)) * 2;
    Rect {
        x: inner.x + indent,
        width: inner.width.saturating_sub(indent),
        ..inner
    }
}
