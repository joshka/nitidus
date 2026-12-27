//! The images of an HTML message: which are shown, how large, and drawing them.
//!
//! The terminal draws an image over cells the app must then leave alone, so images are drawn last
//! of all, over places the body left free for them. One that a panel or a notice has reached in the
//! meantime is left out of that frame, and its words, drawn with the body, show instead.

use std::collections::HashMap;

use image::DynamicImage;
use ratatui::prelude::*;
use ratatui_image::picker::Picker;
use ratatui_image::sliced::{SignedPosition, SlicedImage, SlicedProtocol};
use ratatui_image::{FilterType, Resize};

use crate::mail::{Image, Run, Showing, Source};
use crate::ui::layout::cells;
use crate::ui::theme;

/// The CSS pixels one column stands for, so images are as wide beside the text as in a browser.
const COLUMN: u32 = 8;

/// The most rows an image takes, so a tall one leaves some text in view.
const TALLEST: u32 = 24;

/// Columns between images side by side.
const GAP: u16 = 1;

/// The images of the message shown.
#[derive(Default)]
pub struct Pictures {
    /// How the terminal draws images, `None` when it can't or shouldn't.
    picker: Option<Picker>,

    /// Every image the message's HTML has.
    images: Vec<Image>,

    /// Those that are here, by their place among them.
    arrived: HashMap<usize, DynamicImage>,

    /// Those drawn before, as the terminal takes them, and the size they were made for. `None` for
    /// one that couldn't be made.
    encoded: HashMap<usize, (Size, Option<SlicedProtocol>)>,

    /// Where they go in this frame.
    placed: Vec<Placed>,

    /// Whether those on the web were asked for.
    asked: bool,
}

/// An image's place on the screen.
struct Placed {
    /// Which image.
    spot: Spot,

    /// The body it is in.
    body: Rect,

    /// The row of the body it starts on, before the first when its top is scrolled away.
    top: i16,
}

/// An image's place in the message.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Spot {
    /// The image, by its place among the message's.
    image: usize,

    /// The column it starts at.
    x: u16,

    /// How large it is.
    size: Size,
}

/// A part of a page, from top to bottom.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Row {
    /// A line of text.
    Words(Vec<Run>),

    /// Images side by side.
    Images(Vec<Spot>),
}

impl Pictures {
    /// None yet, drawn the same way as these.
    pub fn cleared(&mut self) -> Self {
        Self {
            picker: self.picker.take(),
            ..Self::default()
        }
    }

    /// Draws with `picker` from now on, or not at all.
    pub fn draw_with(&mut self, picker: Option<Picker>) {
        self.picker = picker;
        self.encoded.clear();
    }

    /// Has the terminal told every image again, after another program had it.
    pub fn send_again(&mut self) {
        self.encoded.clear();
    }

    /// Whether images can be drawn.
    pub const fn can_draw(&self) -> bool {
        self.picker.is_some()
    }

    /// Starts on the images of another message.
    pub fn start(&mut self, images: Vec<Image>) {
        *self = Self {
            images,
            ..self.cleared()
        };
    }

    /// Takes in images that were got.
    pub fn arrive(&mut self, arrived: Vec<(usize, DynamicImage)>) {
        self.arrived.extend(arrived);
    }

    /// The images that came with the message and aren't read yet.
    pub fn unread(&self) -> Vec<(usize, Source)> {
        self.missing(Image::is_here)
    }

    /// The images only a web server has, not counting those there to report back.
    pub fn remote(&self) -> Vec<(usize, Source)> {
        self.missing(|image| matches!(image.source, Source::Remote(_)))
    }

    /// As [`Self::remote`], once: asking again would tell the sender again.
    pub fn ask_for_remote(&mut self) -> Vec<(usize, Source)> {
        self.asked = true;
        self.remote()
    }

    /// How many images there are to offer from the web.
    pub fn offered(&self) -> usize {
        if self.asked { 0 } else { self.remote().len() }
    }

    /// The images `wanted` picks that could be drawn, were they here.
    fn missing(&self, wanted: impl Fn(&Image) -> bool) -> Vec<(usize, Source)> {
        if !self.can_draw() {
            return Vec::new();
        }
        let images = self.images.iter().enumerate();
        let missing = images.filter(|(index, image)| {
            wanted(image) && !image.is_tiny() && !self.arrived.contains_key(index)
        });
        missing
            .map(|(index, image)| (index, image.source.clone()))
            .collect()
    }

    /// Whether the message is worth reading as HTML for its images, though it has plain text.
    pub fn need_the_page(&self) -> bool {
        let seen = |image: &Image| image.is_here() && !image.is_tiny();
        self.can_draw() && (!self.arrived.is_empty() || self.images.iter().any(seen))
    }

    /// How each image is shown in the page. One that came with the message is named when it can't
    /// be drawn, as it is part of what was said.
    pub fn showing(&self) -> Vec<Showing> {
        let showing = |(index, image): (usize, &Image)| {
            if self.arrived.contains_key(&index) {
                Showing::Drawn
            } else if image.is_here() && !image.is_tiny() {
                Showing::Words(named(image))
            } else {
                Showing::AsWritten
            }
        };
        self.images.iter().enumerate().map(showing).collect()
    }

    /// `page` in rows no wider than `width`, its images above or below the line they are in: above
    /// when they come before its words. A line of nothing but images makes way for them.
    pub fn arrange(&self, page: &[Vec<Run>], width: u16) -> Vec<Row> {
        page.iter()
            .flat_map(|line| self.arrange_line(line, width))
            .collect()
    }

    /// One line of a page in rows.
    fn arrange_line(&self, line: &[Run], width: u16) -> Vec<Row> {
        if line.iter().all(|run| run.image.is_none()) {
            return vec![Row::Words(line.to_vec())];
        }
        let worded = |run: &Run| !run.text.trim().is_empty();
        let first_word = line.iter().position(worded).unwrap_or(line.len());
        let (before, after) = line.split_at(first_word);
        let words = before
            .iter()
            .filter(|run| run.link.is_some())
            .chain(after)
            .cloned();
        let words: Vec<Run> = words.collect();
        let mut rows = self.side_by_side(before, width);
        if !words.is_empty() {
            rows.push(Row::Words(words));
        }
        rows.extend(self.side_by_side(after, width));
        rows
    }

    /// The images in `runs` from left to right, going on below when there is no more room.
    fn side_by_side(&self, runs: &[Run], width: u16) -> Vec<Row> {
        let mut rows: Vec<Vec<Spot>> = Vec::new();
        for image in runs.iter().filter_map(|run| run.image) {
            let Some(size) = self.size(image, width) else {
                continue;
            };
            let last = rows.last().and_then(|row| row.last());
            let x = last.map_or(0, |last| last.x + last.size.width + GAP);
            if x > 0 && x + size.width <= width {
                rows.last_mut()
                    .into_iter()
                    .for_each(|row| row.push(Spot { image, x, size }));
            } else {
                rows.push(vec![Spot { image, x: 0, size }]);
            }
        }
        rows.into_iter().map(Row::Images).collect()
    }

    /// How many cells an image takes in a body `width` wide: as large beside the text as the page
    /// has it, unless that is too wide or too tall.
    fn size(&self, image: usize, width: u16) -> Option<Size> {
        let picture = self.arrived.get(&image)?;
        let cell = self.picker.as_ref()?.font_size();
        let asked = self.images.get(image).and_then(|image| image.width);
        let columns = asked.unwrap_or(picture.width()).div_ceil(COLUMN);
        let columns = columns.clamp(1, u32::from(width.max(1)));
        let across = picture.width() * u32::from(cell.height);
        let down = picture.height() * u32::from(cell.width);
        let rows = (columns * down).div_ceil(across.max(1)).max(1);
        let (columns, rows) = if rows > TALLEST {
            ((TALLEST * across / down.max(1)).clamp(1, columns), TALLEST)
        } else {
            (columns, rows)
        };
        Some(Size::new(cells(columns as usize), cells(rows as usize)))
    }

    /// Leaves room for an image `top` rows into `body`, with its words there until it is drawn.
    pub fn place(&mut self, spot: Spot, top: i32, body: Rect, buf: &mut Buffer) {
        let Ok(top) = i16::try_from(top) else {
            return;
        };
        let placed = Placed { spot, body, top };
        let area = placed.area();
        if area.is_empty() {
            return;
        }
        let words = self.images.get(spot.image).map_or_default(named);
        let style = Style::new().fg(theme().dim).add_modifier(Modifier::ITALIC);
        buf.set_stringn(area.x, area.y, words, usize::from(area.width), style);
        self.placed.push(placed);
    }

    /// Draws the images placed in this frame, once everything else is on the screen.
    pub fn draw(&mut self, buf: &mut Buffer) {
        for placed in std::mem::take(&mut self.placed) {
            let area = placed.area();
            if is_covered(area, buf) {
                continue;
            }
            let position = SignedPosition::from((placed.spot.x.cast_signed(), placed.top));
            if let Some(image) = self.encoded(placed.spot) {
                area.positions().for_each(|at| {
                    buf[at].set_symbol(" ");
                });
                SlicedImage::new(image, position).render(placed.body, buf);
            }
        }
    }

    /// The image at `spot` as the terminal takes it, made when it is first drawn at that size.
    fn encoded(&mut self, spot: Spot) -> Option<&SlicedProtocol> {
        let Spot { image, size, .. } = spot;
        if self
            .encoded
            .get(&image)
            .is_none_or(|(made, _)| *made != size)
        {
            let picker = self.picker.as_ref()?;
            let picture = self.arrived.get(&image)?.clone();
            let fit = Resize::Scale(Some(FilterType::Triangle));
            let made = SlicedProtocol::new_with_resize(picker, picture, size, fit);
            self.encoded.insert(image, (size, made.ok()));
        }
        self.encoded.get(&image)?.1.as_ref()
    }
}

impl Placed {
    /// The part of the screen it takes, without what is scrolled away.
    fn area(&self) -> Rect {
        let Self { spot, body, top } = self;
        let bottom = i32::from(*top) + i32::from(spot.size.height);
        let bottom = bottom.clamp(0, i32::from(body.height));
        let top = i32::from(*top).clamp(0, bottom);
        let row = |row: i32| u16::try_from(row).unwrap_or_default();
        let area = Rect {
            x: body.x + spot.x,
            y: body.y + row(top),
            width: spot.size.width,
            height: row(bottom - top),
        };
        area.intersection(*body)
    }
}

impl Row {
    /// How many rows of the screen it takes when nothing wraps.
    pub fn height(&self) -> u16 {
        match self {
            Self::Words(_) => 1,
            Self::Images(spots) => {
                let heights = spots.iter().map(|spot| spot.size.height);
                heights.max().unwrap_or_default()
            }
        }
    }
}

/// Whether something has been drawn over `area`, or dimmed it, since the body was. Every panel has
/// a background of its own.
fn is_covered(area: Rect, buf: &Buffer) -> bool {
    let reader = theme().reader;
    area.positions().any(|at| buf[at].bg != reader)
}

/// The words for an image that isn't drawn, marked so they don't read as the sender's.
fn named(image: &Image) -> String {
    format!("▣ {}", image.words)
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;
    use crate::mail::html_lines;

    /// `html` with every image here, 80 pixels wide and 40 tall, and a cell twice as tall as wide.
    fn pictures(html: &str) -> (Pictures, Vec<Vec<Run>>) {
        let count = html.matches("<img").count();
        let image = Image {
            source: Source::of("https://x.test/a.png"),
            words: "a cat".to_owned(),
            width: None,
            height: None,
        };
        let mut pictures = Pictures::default();
        pictures.draw_with(Some(Picker::halfblocks()));
        pictures.start(vec![image; count]);
        pictures.arrive(
            (0..count)
                .map(|index| (index, DynamicImage::new_rgb8(80, 40)))
                .collect(),
        );
        let page = html_lines(html, 40, &pictures.showing());
        (pictures, page)
    }

    /// What each row holds: its text, or where its images start.
    fn rows(html: &str, width: u16) -> Vec<String> {
        let (pictures, page) = pictures(html);
        let row = |row: &Row| match row {
            Row::Words(runs) => runs.iter().map(|run| run.text.as_str()).collect(),
            Row::Images(spots) => {
                let starts = spots.iter().map(|spot| format!("[{}]", spot.x));
                starts.collect()
            }
        };
        pictures.arrange(&page, width).iter().map(row).collect()
    }

    #[rstest]
    #[case::alone("<p><img src=a></p>", &["[0]"])]
    #[case::before_words("<p><img src=a>words</p>", &["[0]", "words"])]
    #[case::after_words("<p>words <img src=a></p>", &["words ", "[0]"])]
    #[case::side_by_side("<p><img src=a><img src=b></p>", &["[0][11]"])]
    #[case::out_of_room("<p><img src=a><img src=b><img src=c></p>", &["[0][11]", "[0]"])]
    #[case::linked("<p><a href=x><img src=a></a></p>", &["[0]", ""])]
    fn images_go_above_or_below_their_line(#[case] html: &str, #[case] expected: &[&str]) {
        assert_eq!(rows(html, 30), expected);
    }

    #[rstest]
    #[case::as_wide_as_the_page_says(80, 40, Some(160), (20, 5))]
    #[case::as_it_is(80, 40, None, (10, 3))]
    #[case::no_wider_than_the_body(1600, 400, None, (30, 4))]
    #[case::not_too_tall(100, 1600, None, (3, 24))]
    fn an_image_is_as_large_as_in_a_browser_where_it_fits(
        #[case] width: u32,
        #[case] height: u32,
        #[case] asked: Option<u32>,
        #[case] size: (u16, u16),
    ) {
        let (mut pictures, _) = pictures("<img src=a>");
        pictures.images[0].width = asked;
        pictures.arrive(vec![(0, DynamicImage::new_rgb8(width, height))]);

        assert_eq!(pictures.size(0, 30), Some(size.into()));
    }

    #[rstest]
    #[case::in_view(1, "", 3)]
    #[case::top_scrolled_away(-2, "", 1)]
    #[case::under_a_panel(1, "Panel", 0)]
    fn an_image_is_drawn_unless_something_is_over_it(
        #[case] top: i32,
        #[case] panel: &str,
        #[case] rows: usize,
    ) {
        let (mut pictures, _) = pictures("<img src=a>");
        let body = Rect::new(0, 0, 30, 6);
        let mut buf = Buffer::empty(body);
        buf.set_style(body, theme().base(theme().reader));
        let size = Size::new(10, 3);
        pictures.place(
            Spot {
                image: 0,
                x: 0,
                size,
            },
            top,
            body,
            &mut buf,
        );
        buf.set_string(4, 3, panel, theme().base(theme().bg));

        pictures.draw(&mut buf);

        let text = crate::ui::test_support::text(&buf);
        let drawn = body
            .rows()
            .filter(|row| buf[(0, row.y)].bg != theme().reader);
        assert_eq!(drawn.count(), rows, "{text}");
        assert_eq!(text.contains("▣ a cat"), rows == 0, "{text}");
    }
}
