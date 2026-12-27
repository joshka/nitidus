//! The demo's images, drawn here so the repository holds no binaries.

use std::io::Cursor;

use anyhow::{Context, Result};
use image::{DynamicImage, ImageFormat, Rgba, RgbaImage};

/// The newsletter's two colors.
const TEAL: Rgba<u8> = Rgba([14, 124, 134, 255]);

/// See [`TEAL`].
const AMBER: Rgba<u8> = Rgba([242, 163, 60, 255]);

/// How tall each bar of the chart is, in pixels.
const BARS: [u32; 12] = [28, 36, 34, 52, 60, 58, 84, 92, 118, 124, 150, 176];

/// The newsletter's logo: a prompt and its cursor, on nothing, as a PNG.
pub fn logo() -> Result<Vec<u8>> {
    let image = RgbaImage::from_fn(240, 64, |x, y| {
        let from_middle = y.abs_diff(32);
        let chevron = from_middle < 24 && (x + from_middle).abs_diff(36) < 7;
        let cursor = (48..56).contains(&y) && (52..92).contains(&x);
        let stripes = x > 108 && y % 16 < 8 && x < 232 - (y / 16) * 28 && (8..56).contains(&y);
        match (chevron || cursor, stripes) {
            (true, _) => TEAL,
            (false, true) => Rgba([40, 44, 52, 255]),
            (false, false) => Rgba([0, 0, 0, 0]),
        }
    });
    png(image)
}

/// A bar chart that goes up, as a PNG.
pub fn chart() -> Result<Vec<u8>> {
    let image = RgbaImage::from_fn(560, 210, |x, y| {
        let bar = BARS.get((x / 46) as usize).copied().unwrap_or_default();
        let filled = (8..42).contains(&(x % 46)) && 200 - bar.min(200) < y && y < 200;
        match (filled, y) {
            (true, _) if x / 46 == 11 => AMBER,
            (true, _) => TEAL,
            (false, 200..203) => Rgba([120, 124, 130, 255]),
            (false, _) if y % 50 == 0 => Rgba([225, 228, 232, 255]),
            (false, _) => Rgba([250, 250, 248, 255]),
        }
    });
    png(image)
}

/// `image` as a PNG file.
fn png(image: RgbaImage) -> Result<Vec<u8>> {
    let mut file = Cursor::new(Vec::new());
    let image = DynamicImage::ImageRgba8(image);
    image
        .write_to(&mut file, ImageFormat::Png)
        .context("write a PNG")?;
    Ok(file.into_inner())
}
