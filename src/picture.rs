//! Decoding the images in mail, which anyone may have written, into ones ready to draw.

use std::io::Cursor;

use image::{DynamicImage, GenericImageView as _, ImageDecoder as _, ImageReader, Limits, Rgba};

/// The most pixels an image may have on a side, and the most memory decoding may take, so a small
/// file can't claim to be a huge image.
const MOST_PIXELS: u32 = 16_384;

/// See [`MOST_PIXELS`].
const MOST_MEMORY: u64 = 256 * 1024 * 1024;

/// The most pixels kept on a side, more than a message is ever wide.
const KEPT_PIXELS: u32 = 1600;

/// An image no larger than this either way is a spacer or a tracker.
const TINY: u32 = 2;

/// Pixels less opaque than this let the background through.
const OPAQUE: u8 = 250;

/// How bright an image must be on average, of 255, to be lost on a white page.
const BRIGHT: u64 = 200;

/// The page most images are drawn for.
const LIGHT_PAGE: Rgba<u8> = Rgba([255, 255, 255, 255]);

/// The page bright ones are drawn for.
const DARK_PAGE: Rgba<u8> = Rgba([32, 32, 32, 255]);

/// The image in `bytes`, upright, on a page, and no larger than is useful. `None` when it can't be
/// read, or has nothing to see.
pub fn decode(bytes: &[u8]) -> Option<DynamicImage> {
    let mut reader = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    let mut limits = Limits::default();
    limits.max_image_width = Some(MOST_PIXELS);
    limits.max_image_height = Some(MOST_PIXELS);
    limits.max_alloc = Some(MOST_MEMORY);
    reader.limits(limits);
    let mut decoder = reader.into_decoder().ok()?;
    let orientation = decoder.orientation().ok()?;
    let mut image = DynamicImage::from_decoder(decoder).ok()?;
    if image.width() <= TINY || image.height() <= TINY {
        return None;
    }
    if image.width().max(image.height()) > KEPT_PIXELS {
        image = image.thumbnail(KEPT_PIXELS, KEPT_PIXELS);
    }
    image.apply_orientation(orientation);
    Some(on_page(image))
}

/// `image` with a page behind it where it is see-through. Most are drawn for a white page, where
/// dark words on a clear background can be read; on a dark theme they couldn't be.
fn on_page(image: DynamicImage) -> DynamicImage {
    if !image.color().has_alpha() {
        return image;
    }
    let solid = image.pixels().filter(|(_, _, pixel)| pixel[3] >= OPAQUE);
    let brightness = solid.map(|(_, _, Rgba([r, g, b, _]))| {
        (u64::from(r) * 3 + u64::from(g) * 6 + u64::from(b)) / 10
    });
    let (count, total) = brightness.fold((0, 0), |(count, total), one| (count + 1, total + one));
    let page = if total > BRIGHT * count {
        DARK_PAGE
    } else {
        LIGHT_PAGE
    };
    let mut behind = image::RgbaImage::from_pixel(image.width(), image.height(), page);
    image::imageops::overlay(&mut behind, &image, 0, 0);
    DynamicImage::ImageRgba8(behind)
}

#[cfg(test)]
mod tests {
    use image::{ImageFormat, RgbaImage};
    use rstest::rstest;

    use super::*;

    /// A PNG of one `color`.
    fn png(width: u32, height: u32, color: [u8; 4]) -> Vec<u8> {
        let image = DynamicImage::ImageRgba8(RgbaImage::from_pixel(width, height, Rgba(color)));
        let mut bytes = Cursor::new(Vec::new());
        image.write_to(&mut bytes, ImageFormat::Png).expect("a PNG");
        bytes.into_inner()
    }

    #[rstest]
    #[case::as_it_is(40, 30, Some((40, 30)))]
    #[case::made_smaller(3200, 800, Some((1600, 400)))]
    #[case::a_tracker(1, 1, None)]
    #[case::a_spacer(600, 1, None)]
    fn an_image_is_kept_at_a_useful_size(
        #[case] width: u32,
        #[case] height: u32,
        #[case] kept: Option<(u32, u32)>,
    ) {
        let decoded = decode(&png(width, height, [9, 9, 9, 255]));

        assert_eq!(decoded.map(|image| image.dimensions()), kept);
    }

    #[test]
    fn what_is_no_image_is_none() {
        assert_eq!(decode(b"<html>Not found</html>"), None);
    }

    #[rstest]
    #[case::dark_words([20, 20, 20, 255], [255, 255, 255, 255])]
    #[case::light_words([240, 240, 240, 255], [32, 32, 32, 255])]
    fn see_through_parts_get_a_page_the_rest_shows_on(#[case] ink: [u8; 4], #[case] page: [u8; 4]) {
        let mut logo = RgbaImage::from_pixel(8, 8, Rgba([0, 0, 0, 0]));
        logo.put_pixel(3, 3, Rgba(ink));

        let shown = on_page(DynamicImage::ImageRgba8(logo));

        assert_eq!(
            (shown.get_pixel(0, 0).0, shown.get_pixel(3, 3).0),
            (page, ink)
        );
    }
}
