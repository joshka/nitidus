//! Drawing the envelope list: a header line, then bands and rows scrolled to keep the selection in
//! view, a sticky band, and a thin scrollbar.

use itertools::Itertools as _;
use ratatui::prelude::*;
use ratatui::widgets::{Clear, Widget};

use super::layout::{Banding, Density, ListLayout, Paging};
use super::row::{Row, RowState, Shape};
use super::{EnvelopeList, Extent, InView, Loading};
use crate::mail::Envelope;
use crate::model::row_parts;
use crate::ui::dates::Section;
use crate::ui::layout::{Emphasis, Placeholder, Trouble, below, cells, line};
use crate::ui::movement::Movement;
use crate::ui::theme;

/// Lines above the rows: a gap, the header, and another gap.
const HEADER_LINES: u16 = 3;

impl Widget for &mut EnvelopeList {
    fn render(self, area: Rect, buf: &mut Buffer) {
        let t = theme();
        buf.set_style(area, t.base(t.bg));
        let body = self.render_title(area, buf);
        if self.envelopes.is_empty() {
            self.render_empty(body, buf);
            return;
        }
        let layout = self.layout();
        self.height = usize::from(body.height);
        self.offset = if self.keeps == InView::Rows {
            self.offset.min(layout.total.saturating_sub(self.height))
        } else {
            layout.scroll_to(self.selected, self.offset, self.height)
        };
        let view = Viewport {
            area: body,
            offset: self.offset,
        };
        self.render_lines(&layout, view, buf);
        render_scrollbar(&layout, view, buf);
    }
}

/// The part of the layout on screen: the area drawn into and the first line shown.
#[derive(Clone, Copy)]
struct Viewport {
    /// Where the rows are drawn.
    area: Rect,

    /// The first layout line shown.
    offset: usize,
}

impl Viewport {
    /// The screen rows of layout lines `top..top + height`, clipped to the viewport; `None` when
    /// none of them shows.
    fn rows(self, top: usize, height: usize) -> Option<Rect> {
        let start = top.saturating_sub(self.offset);
        let end = (top + height)
            .checked_sub(self.offset)?
            .min(usize::from(self.area.height));
        (start < end).then(|| Rect {
            y: self.area.y + cells(start),
            height: cells(end - start),
            ..self.area
        })
    }
}

impl EnvelopeList {
    /// What an empty list says in place of rows: why it is empty, as far as is known.
    fn render_empty(&self, area: Rect, buf: &mut Buffer) {
        if let Some(trouble) = &self.trouble {
            Trouble(trouble).render(area, buf);
        } else if self.loading == Loading::FirstPage {
            Placeholder("Loading…").render(area, buf);
        } else {
            Placeholder("No messages").render(area, buf);
        }
    }

    /// The header, a slim bar above columns and a line with gaps otherwise; answers what is left.
    fn render_title(&self, area: Rect, buf: &mut Buffer) -> Rect {
        let (header, lines) = if self.columns {
            buf.set_style(line(area, 0), Style::new().bg(theme().header));
            (0, 1)
        } else {
            (1, HEADER_LINES)
        };
        self.render_header(line(area, header).inner(Margin::new(2, 0)), buf);
        below(area, lines)
    }

    /// The mailbox name, counts, marks and search on the left; the thread view on the right.
    fn render_header(&self, area: Rect, buf: &mut Buffer) {
        Line::from(self.header_spans()).render(area, buf);
        let modes = [(self.threaded, "threads"), (self.compact, "compact")];
        let shown: Vec<&str> = modes
            .into_iter()
            .filter_map(|(on, name)| on.then_some(name))
            .collect();
        if !shown.is_empty() {
            Line::styled(
                format!("{} ", shown.join(" · ")),
                Style::new().fg(theme().accent),
            )
            .right_aligned()
            .render(area, buf);
        }
    }

    /// The header's left side: the mailbox, its count, then what is unread, marked or searched.
    fn header_spans(&self) -> Vec<Span<'static>> {
        let t = theme();
        let more = if self.extent == Extent::Part { "+" } else { "" };
        let title = Style::new().fg(t.fg).add_modifier(Modifier::BOLD);
        let mut spans = vec![
            Span::styled(self.title.clone(), title),
            Span::styled(format!("  {}{more}", self.len()), Style::new().fg(t.dim)),
        ];
        spans.extend(self.header_notes());
        spans
    }

    /// The unread and marked counts, and the active search, each when there is one.
    fn header_notes(&self) -> Vec<Span<'static>> {
        let t = theme();
        let unread = self.unread();
        let marked = self.marked.len();
        let mut notes = Vec::new();
        if unread > 0 {
            notes.push(Span::styled(
                format!(" · {unread} unread"),
                Style::new().fg(t.unread),
            ));
        }
        if marked > 0 {
            notes.push(Span::styled(
                format!(" · {marked} marked"),
                Style::new().fg(t.ok),
            ));
        }
        if let Some(search) = &self.search {
            notes.push(Span::styled("   ⌕ ", Style::new().fg(t.accent)));
            notes.push(Span::styled(
                format!(" {search} "),
                Style::new().fg(t.fg).bg(t.chip),
            ));
        }
        notes
    }

    /// Scrolls the rows a line and leaves the selection on its message, as a page scrolls.
    pub fn scroll(&mut self, movement: Movement) {
        let last = self.layout().total.saturating_sub(self.height);
        let offset = movement.scroll(cells(self.offset), cells(self.height));
        self.offset = usize::from(offset).min(last);
        self.keeps = InView::Rows;
    }

    /// Whether the last rows are in view.
    pub(super) fn shows_end(&self) -> bool {
        self.offset + self.height >= self.layout().total
    }

    /// Selects the message drawn at `row` of the list, answering whether that changed the
    /// selection.
    pub fn click(&mut self, row: u16) -> bool {
        let header = if self.columns { 1 } else { HEADER_LINES };
        let Some(line) = row.checked_sub(header) else {
            return false;
        };
        let under = self.layout().row_at(self.offset + usize::from(line));
        self.follow();
        under.is_some_and(|index| std::mem::replace(&mut self.selected, index) != index)
    }

    /// The layout of the current envelopes.
    fn layout(&self) -> ListLayout {
        let sections = self
            .envelopes
            .iter()
            .map(|envelope| Section::of(envelope.date));
        let banding = if self.threaded {
            Banding::None
        } else {
            Banding::BySection
        };
        let paging = if self.extent == Extent::Part {
            Paging::More
        } else {
            Paging::Complete
        };
        ListLayout::new(sections, banding, paging, self.density())
    }

    /// How tall rows are.
    const fn density(&self) -> Density {
        if self.compact || self.columns {
            Density::Compact
        } else {
            Density::Comfortable
        }
    }

    /// The bands, rows, sticky band and "more" note on screen.
    fn render_lines(&self, layout: &ListLayout, view: Viewport, buf: &mut Buffer) {
        for &(top, section) in &layout.bands {
            if let Some(area) = view.rows(top, 1) {
                render_band(section, area, buf);
            }
        }
        self.render_rows(layout, view, buf);
        if let Some(section) = layout.sticky(view.offset) {
            render_band(section, line(view.area, 0), buf);
        }
        if let Some(area) = layout.more.and_then(|more| view.rows(more, 1)) {
            let note = if self.loading == Loading::More {
                "Loading more…"
            } else {
                "More below"
            };
            Placeholder(note).render(area, buf);
        }
    }

    /// Every row wholly on screen.
    fn render_rows(&self, layout: &ListLayout, view: Viewport, buf: &mut Buffer) {
        let row_height = self.density().drawn_lines();
        for (index, envelope) in self.envelopes.iter().enumerate() {
            let area = view.rows(layout.tops[index], row_height);
            if let Some(area) = area.filter(|area| usize::from(area.height) == row_height) {
                Row {
                    envelope,
                    state: self.row_state(index),
                    bundle: self.bundles.summary(envelope),
                    place: self.place(envelope),
                }
                .render(area, buf);
            }
        }
    }

    /// The names of the mailbox `envelope` is in, on a row drawn from several, and of its labels.
    fn place(&self, envelope: &Envelope) -> Option<String> {
        let mailbox = row_parts(&envelope.id).and_then(|(mailbox, _)| self.places.get(mailbox));
        let message_id = envelope.message_id.as_ref();
        let labels = message_id.and_then(|id| self.labels.get(id)).into_iter();
        let names: Vec<&str> = mailbox
            .into_iter()
            .chain(labels.flatten())
            .map(String::as_str)
            .unique()
            .collect();
        (!names.is_empty()).then(|| names.join(" "))
    }

    /// How the row at `index` is shown.
    fn row_state(&self, index: usize) -> RowState {
        RowState {
            emphasis: Emphasis::of_row(index, self.selected, self.focus),
            marked: self.marked.contains(&self.envelopes[index].id),
            depth: self.depth.get(index).copied().unwrap_or_default(),
            shape: match (self.columns, self.compact) {
                (true, _) => Shape::Columns,
                (false, true) => Shape::Compact,
                (false, false) => Shape::TwoLines,
            },
            subjects: self.subjects,
        }
    }
}

/// A date band.
fn render_band(section: Section, area: Rect, buf: &mut Buffer) {
    let t = theme();
    Clear.render(area, buf);
    buf.set_style(area, Style::new().bg(t.band));
    let label = Style::new().fg(t.faint).add_modifier(Modifier::BOLD);
    Line::styled(format!("  {}", section.label()), label).render(area, buf);
}

/// A one-cell scrollbar on the right edge, when the list is taller than the view.
fn render_scrollbar(layout: &ListLayout, view: Viewport, buf: &mut Buffer) {
    let height = usize::from(view.area.height);
    if layout.total <= height || view.area.width <= 2 {
        return;
    }
    let t = theme();
    let thumb = (height * height / layout.total).max(1);
    let start = view.offset * height / layout.total;
    let x = view.area.right() - 1;
    for row in 0..height {
        let color = if (start..start + thumb).contains(&row) {
            t.dim
        } else {
            t.band
        };
        buf[(x, view.area.y + cells(row))]
            .set_symbol("▕")
            .set_fg(color);
    }
}

#[cfg(test)]
mod tests {
    use insta::assert_snapshot;

    use super::super::Keep;
    use super::*;
    use crate::mail::fixtures::envelope;
    use crate::ui::layout::PaneFocus;
    use crate::ui::movement::Navigate;
    use crate::ui::test_support::render;

    fn list() -> EnvelopeList {
        let mut list = EnvelopeList::loading("INBOX".into());
        list.show(
            vec![
                envelope("1", "Ada", "Notes on the loop", 9, &[]),
                envelope("2", "Grace", "Compiler meeting", 8, &["seen", "flagged"]),
                envelope("3", "Ken", "Trusting trust", 7, &["seen"]),
            ],
            Keep::Top,
        );
        list.loading = Loading::Idle;
        list.focus = PaneFocus::Focused;
        list
    }

    #[test]
    fn rows_sit_under_their_date_band_with_unread_and_flags_marked() {
        let mut list = list();

        let screen = render(44, 13, |area, buf| list.render(area, buf));

        assert_snapshot!(screen, @"

          INBOX  3 · 1 unread

          Older                                    ▕
                                                   ▕
        ▌ ● Ada                         2020-01-09 ▕
        ▌   Notes on the loop                      ▕
                                                   ▕
            Grace                     ★ 2020-01-08 ▕
            Compiler meeting                       ▕
                                                   ▕
            Ken                         2020-01-07 ▕
            Trusting trust                         ▕
        ");
    }

    #[test]
    fn marks_and_an_unfinished_mailbox_show_in_the_header() {
        let mut list = list();
        list.toggle_mark();
        list.navigate(Movement::Down);
        list.extent = Extent::Part;

        let screen = render(44, 14, |area, buf| list.render(area, buf));

        assert_snapshot!(screen, @"

          INBOX  3+ · 1 unread · 1 marked

          Older                                    ▕
                                                   ▕
        ▌ ✓ Ada                         2020-01-09 ▕
        ▌   Notes on the loop                      ▕
                                                   ▕
        ▌   Grace                     ★ 2020-01-08 ▕
        ▌   Compiler meeting                       ▕
                                                   ▕
            Ken                         2020-01-07 ▕
            Trusting trust                         ▕
                                                   ▕
        ");
    }

    #[test]
    fn compact_rows_put_sender_subject_and_date_on_one_line() {
        let mut list = list();
        list.toggle_compact();

        let screen = render(60, 7, |area, buf| list.render(area, buf));

        assert_snapshot!(screen, @"

          INBOX  3 · 1 unread                             compact

          Older
        ▌ ● Ada              Notes on the loop          2020-01-09
            Grace            Compiler meeting         ★ 2020-01-08
            Ken              Trusting trust             2020-01-07
        ");
    }

    #[test]
    fn the_band_stuck_to_the_top_covers_the_row_under_it() {
        let mut list = list();
        list.toggle_compact();
        render(60, 6, |area, buf| list.render(area, buf));

        list.scroll(Movement::Down);
        let screen = render(60, 6, |area, buf| list.render(area, buf));

        assert_eq!(
            screen
                .lines()
                .nth(3)
                .map(|row| row.trim_end_matches(['▕', ' '])),
            Some("  Older")
        );
    }

    #[test]
    fn a_list_that_could_not_be_loaded_says_why_in_full() {
        let mut list = EnvelopeList::loading("INBOX".into());
        list.trouble = Some("Parse TOML config `/home/rae/config.toml` error: line 3".into());

        let screen = render(40, 11, |area, buf| list.render(area, buf));

        assert_snapshot!(screen, @"

        INBOX  0


        ✗ Couldn't load mail

        Parse TOML config
        `/home/rae/config.toml` error: line
        3
        ");
    }

    #[test]
    fn an_empty_list_says_whether_it_is_still_loading() {
        let mut loading = EnvelopeList::loading("INBOX".into());
        let mut empty = EnvelopeList::default();

        let screens = [
            render(30, 6, |area, buf| loading.render(area, buf)),
            render(30, 6, |area, buf| empty.render(area, buf)),
        ];

        assert_snapshot!(screens.join("\n---\n"), @"

          INBOX  0


                   Loading…

        ---

            0


                 No messages
        ");
    }
}
