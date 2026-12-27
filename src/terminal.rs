//! The terminal around the app: its background color while nitidus runs, what it reports, and the
//! notifications it shows.
//!
//! OSC 11 paints the whole terminal (window padding and any cell nitidus doesn't draw) in the
//! theme's base color, and OSC 111 restores the user's own on exit or panic.

use std::io::Write as _;

use anyhow::Result;
use ratatui::DefaultTerminal;
use ratatui::style::Color;
use ratatui_image::picker::Picker;

use crate::settings::Mouse;

/// Restores the terminal's own background color.
const RESET_BACKGROUND: &str = "\x1b]111\x1b\\";

/// Asks to be told when the window comes to the front or leaves it.
const REPORT_FOCUS: &str = "\x1b[?1004h";

/// Asks for clicks and the wheel, but not for every move of the pointer.
const REPORT_MOUSE: &str = "\x1b[?1000h\x1b[?1006h";

/// Stops both.
const REPORT_NOTHING: &str = "\x1b[?1006l\x1b[?1000l\x1b[?1004l";

/// How the terminal draws images, by asking it. The answers come back like key presses, so this
/// goes before any is read. `None` when it answers nothing.
pub fn graphics() -> Option<Picker> {
    Picker::from_query_stdio().ok()
}

/// Starts hearing about focus, and about the mouse when it is wanted.
pub fn listen(mouse: Mouse) {
    write_escape(REPORT_FOCUS);
    if mouse == Mouse::On {
        write_escape(REPORT_MOUSE);
    }
}

/// Stops hearing about either, for another program to have the terminal.
pub fn stop_listening() {
    write_escape(REPORT_NOTHING);
}

/// Has the terminal show `text` as a desktop notification (OSC 9), where it can.
pub fn notify(text: &str) {
    write_escape(&notification(text));
}

/// The OSC 9 sequence showing `text`, which comes from mail and so loses its control characters.
fn notification(text: &str) -> String {
    let text: String = text.chars().filter(|c| !c.is_control()).collect();
    format!("\x1b]9;{text}\x1b\\")
}

/// Runs `app` in the alternate screen with the terminal's background set to `background`.
pub fn run<T>(background: Color, app: impl FnOnce(&mut DefaultTerminal) -> Result<T>) -> Result<T> {
    paint(background);
    let hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        stop_listening();
        write_escape(RESET_BACKGROUND);
        hook(info);
    }));
    let result = ratatui::run(app);
    stop_listening();
    write_escape(RESET_BACKGROUND);
    result
}

/// Sets the terminal's own background to `color`.
pub fn paint(color: Color) {
    write_escape(&set_background(color));
}

/// The OSC 11 sequence setting the background to `color`; nothing for a non-RGB color.
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "only an RGB color has a hex form"
)]
fn set_background(color: Color) -> String {
    match color {
        Color::Rgb(r, g, b) => format!("\x1b]11;#{r:02x}{g:02x}{b:02x}\x1b\\"),
        _ => String::new(),
    }
}

/// Writes an escape sequence to the terminal; a terminal that can't take it is left as it is.
fn write_escape(sequence: &str) {
    let mut out = std::io::stdout();
    let _unsupported = out
        .write_all(sequence.as_bytes())
        .and_then(|()| out.flush());
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    #[test]
    fn a_subject_cannot_end_the_notification_and_start_another_sequence() {
        let sequence = notification("Hi\x1b\\\x1b]52;c;ZXZpbA==\x07");

        assert_eq!(sequence, "\x1b]9;Hi\\]52;c;ZXZpbA==\x1b\\");
    }

    #[rstest]
    #[case::rgb(Color::Rgb(0x1a, 0x1b, 0x26), "\x1b]11;#1a1b26\x1b\\")]
    #[case::named(Color::Blue, "")]
    fn only_rgb_backgrounds_are_sent(#[case] color: Color, #[case] sequence: &str) {
        assert_eq!(set_background(color), sequence);
    }
}
