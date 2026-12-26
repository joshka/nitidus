//! Where each part of the list sits, in lines, before any is drawn: a date band and a blank line
//! before each section, a row per envelope, and a line saying more is loading. Compact rows take
//! one line each, and their bands drop the blank line.

use crate::ui::dates::Section;

/// Lines the "more below" note takes, with the gap above it.
const MORE_LINES: usize = 2;

/// The list's layout, in lines from its top.
pub struct ListLayout {
    /// The first line of each envelope's row.
    pub tops: Vec<usize>,

    /// Each date band's line and section.
    pub bands: Vec<(usize, Section)>,

    /// The line of the "more below" note, when another page exists.
    pub more: Option<usize>,

    /// The lines everything takes.
    pub total: usize,

    /// How tall rows and bands are.
    density: Density,
}

impl ListLayout {
    /// Lays out rows for envelopes in `sections`, banded by section unless `banded` is off.
    pub fn new(
        sections: impl IntoIterator<Item = Section>,
        banded: Banding,
        paging: Paging,
        density: Density,
    ) -> Self {
        let mut layout = Self {
            tops: Vec::new(),
            bands: Vec::new(),
            more: None,
            total: 0,
            density,
        };
        let mut previous = None;
        for section in sections {
            if banded == Banding::BySection && previous != Some(section) {
                layout.bands.push((layout.total, section));
                layout.total += density.band_lines();
                previous = Some(section);
            }
            layout.tops.push(layout.total);
            layout.total += density.row_lines();
        }
        if paging == Paging::More {
            layout.more = Some(layout.total);
            layout.total += MORE_LINES;
        }
        layout
    }

    /// The envelope whose row holds `line`, `None` for a band or the space below.
    pub fn row_at(&self, line: usize) -> Option<usize> {
        let index = self
            .tops
            .partition_point(|&top| top <= line)
            .checked_sub(1)?;
        (line < self.tops[index] + self.density.row_lines()).then_some(index)
    }

    /// The offset showing row `selected` (its band too, when it opens a section) in `height`
    /// lines, moving as little as possible from `offset`. The last row brings the "more" note.
    pub fn scroll_to(&self, selected: usize, offset: usize, height: usize) -> usize {
        let top = self.tops[selected];
        let band_lines = self.density.band_lines();
        let opens_section = self.bands.iter().any(|&(band, _)| band + band_lines == top);
        let from = if opens_section { top - band_lines } else { top };
        let is_last = selected + 1 == self.tops.len();
        let to = if is_last {
            self.total
        } else {
            top + self.density.row_lines()
        };
        if from < offset {
            from
        } else if to > offset + height {
            to - height
        } else {
            offset
        }
    }

    /// The section whose band has scrolled above `offset`, which sticks to the top.
    pub fn sticky(&self, offset: usize) -> Option<Section> {
        self.bands
            .iter()
            .rev()
            .find(|&&(band, _)| band < offset)
            .map(|&(_, section)| section)
    }
}

/// How much room each envelope gets.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Density {
    /// Sender over subject, then a gap.
    #[default]
    Comfortable,

    /// One line per envelope, with no gap.
    Compact,
}

impl Density {
    /// Lines an envelope's row takes, its gap included.
    const fn row_lines(self) -> usize {
        match self {
            Self::Comfortable => 3,
            Self::Compact => 1,
        }
    }

    /// Lines an envelope's row draws into, without its gap.
    pub const fn drawn_lines(self) -> usize {
        match self {
            Self::Comfortable => 2,
            Self::Compact => 1,
        }
    }

    /// Lines a date band takes: the band, and a blank line unless compact.
    const fn band_lines(self) -> usize {
        match self {
            Self::Comfortable => 2,
            Self::Compact => 1,
        }
    }
}

/// Whether another page follows the listed envelopes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Paging {
    /// The mailbox is fully listed.
    Complete,

    /// Another page can be loaded.
    More,
}

/// Whether rows are grouped under date bands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Banding {
    /// A band opens each date section.
    BySection,

    /// No bands, as in the thread view.
    None,
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    /// Two rows today and one older, with another page to come: tops 2, 5 and 10, total 15.
    fn layout() -> ListLayout {
        ListLayout::new(
            [Section::Today, Section::Today, Section::Older],
            Banding::BySection,
            Paging::More,
            Density::Comfortable,
        )
    }

    #[test]
    fn bands_open_each_section_and_the_more_note_follows_the_rows() {
        let layout = layout();

        assert_eq!(
            (layout.tops.as_slice(), layout.more, layout.total),
            ([2, 5, 10].as_slice(), Some(13), 15)
        );
    }

    #[rstest]
    #[case::already_in_view(1, 0, 8, 0)]
    #[case::below_scrolls_down(1, 0, 4, 4)]
    #[case::opening_a_section_brings_its_band(2, 12, 4, 8)]
    #[case::the_last_row_brings_the_more_note(2, 0, 4, 11)]
    #[case::above_scrolls_up(0, 6, 4, 0)]
    fn the_selection_scrolls_into_view(
        #[case] selected: usize,
        #[case] offset: usize,
        #[case] height: usize,
        #[case] expected: usize,
    ) {
        assert_eq!(layout().scroll_to(selected, offset, height), expected);
    }

    #[rstest]
    #[case::at_the_top(0, None)]
    #[case::past_the_first_band(3, Some(Section::Today))]
    #[case::past_the_second(9, Some(Section::Older))]
    fn the_band_scrolled_past_sticks(#[case] offset: usize, #[case] sticky: Option<Section>) {
        assert_eq!(layout().sticky(offset), sticky);
    }

    #[test]
    fn the_thread_view_has_no_bands() {
        let layout = ListLayout::new(
            [Section::Today, Section::Older],
            Banding::None,
            Paging::Complete,
            Density::Comfortable,
        );

        assert_eq!((layout.tops, layout.bands.len()), (vec![0, 3], 0));
    }

    #[test]
    fn compact_rows_take_a_line_each_and_bands_lose_their_gap() {
        let layout = ListLayout::new(
            [Section::Today, Section::Today, Section::Older],
            Banding::BySection,
            Paging::More,
            Density::Compact,
        );

        assert_eq!(
            (layout.tops.as_slice(), layout.more, layout.total),
            ([1, 2, 4].as_slice(), Some(5), 7)
        );
    }

    #[test]
    fn a_compact_row_opening_a_section_brings_its_band() {
        let layout = ListLayout::new(
            [Section::Today, Section::Older, Section::Older],
            Banding::BySection,
            Paging::Complete,
            Density::Compact,
        );

        assert_eq!(layout.scroll_to(1, 4, 2), 2);
    }
}
