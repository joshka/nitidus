//! The dimming behind a floating panel, so the panel reads as the only thing taking keys.

use ratatui::prelude::*;
use ratatui::widgets::Widget;

use super::theme;

/// Fades what is already drawn halfway into the theme's `backdrop`.
pub struct Backdrop;

impl Widget for Backdrop {
    fn render(self, area: Rect, buf: &mut Buffer) {
        let into = theme().backdrop;
        for position in area.intersection(buf.area).positions() {
            let cell = &mut buf[position];
            cell.fg = halfway(cell.fg, into);
            cell.bg = halfway(cell.bg, into);
        }
    }
}

/// The color midway between two RGB colors; any other color stays as it is.
fn halfway(from: Color, into: Color) -> Color {
    match (from, into) {
        (Color::Rgb(r, g, b), Color::Rgb(to_r, to_g, to_b)) => {
            Color::Rgb(r.midpoint(to_r), g.midpoint(to_g), b.midpoint(to_b))
        }
        _ => from,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colors_fade_inside_the_area_and_the_text_stays() {
        let t = theme();
        let mut buf = Buffer::empty(Rect::new(0, 0, 2, 1));
        buf.set_string(0, 0, "ab", t.base(t.reader));

        Backdrop.render(Rect::new(0, 0, 1, 1), &mut buf);

        assert_eq!(buf[(0, 0)].symbol(), "a");
        assert_eq!(buf[(0, 0)].fg, halfway(t.fg, t.backdrop));
        assert_eq!(buf[(0, 0)].bg, halfway(t.reader, t.backdrop));
        assert_eq!((buf[(1, 0)].fg, buf[(1, 0)].bg), (t.fg, t.reader));
    }

    #[test]
    fn midway_is_taken_per_channel() {
        assert_eq!(
            halfway(Color::Rgb(0, 100, 200), Color::Rgb(100, 100, 100)),
            Color::Rgb(50, 100, 150)
        );
        assert_eq!(halfway(Color::Reset, Color::Rgb(0, 0, 0)), Color::Reset);
    }
}
