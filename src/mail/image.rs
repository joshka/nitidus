//! The images a message's HTML shows, and where each comes from.

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;

use super::percent_decoded;

/// An image no larger than this either way, in CSS pixels, is a spacer or a tracker.
const TINY: u32 = 2;

/// An image in a message's HTML.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Image {
    /// Where it comes from.
    pub source: Source,

    /// What it shows, in words, empty when the sender gave none.
    pub words: String,

    /// How wide the page wants it, in CSS pixels.
    pub width: Option<u32>,

    /// How tall the page wants it, in CSS pixels.
    pub height: Option<u32>,
}

/// Where an image comes from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Source {
    /// A part of the message.
    Embedded {
        /// What the HTML calls the part.
        content_id: String,

        /// The id a download takes, `None` when the message was kept without it.
        part: Option<String>,
    },

    /// The HTML itself, in base64.
    Written(String),

    /// A web server, which hears of the message being read when it is asked.
    Remote(String),

    /// Nowhere nitidus looks.
    Unknown,
}

impl Image {
    /// Whether it is there to space the page out or to report back, not to be seen.
    pub fn is_tiny(&self) -> bool {
        let tiny = |size: Option<u32>| size.is_some_and(|size| size <= TINY);
        tiny(self.width) || tiny(self.height)
    }

    /// Whether it came with the message, so showing it tells nobody.
    pub fn is_here(&self) -> bool {
        matches!(self.source, Source::Embedded { .. } | Source::Written(_))
    }
}

impl Source {
    /// What an `<img>`'s `src` names.
    pub fn of(address: &str) -> Self {
        let (scheme, rest) = address.split_once(':').unwrap_or_default();
        match scheme.to_ascii_lowercase().as_str() {
            "cid" => Self::Embedded {
                content_id: percent_decoded(rest),
                part: None,
            },
            "http" | "https" => Self::Remote(address.to_owned()),
            "data" => match rest.split_once(";base64,") {
                Some((_, data)) => Self::Written(data.to_owned()),
                None => Self::Unknown,
            },
            _ => Self::Unknown,
        }
    }

    /// The bytes of an image written in the HTML.
    pub fn written(data: &str) -> Option<Vec<u8>> {
        let data: String = data.split_ascii_whitespace().collect();
        STANDARD.decode(data).ok()
    }
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    #[rstest]
    #[case::part("cid:logo%40x.test", Source::Embedded { content_id: "logo@x.test".into(), part: None })]
    #[case::stray_percent("CID:50%", Source::Embedded { content_id: "50%".into(), part: None })]
    #[case::web("https://x.test/a.png", Source::Remote("https://x.test/a.png".into()))]
    #[case::written("data:image/png;base64,SGk=", Source::Written("SGk=".into()))]
    #[case::written_otherwise("data:image/svg+xml,<svg/>", Source::Unknown)]
    #[case::a_file("file:///etc/passwd", Source::Unknown)]
    #[case::relative("logo.png", Source::Unknown)]
    #[case::nothing("", Source::Unknown)]
    fn an_address_says_where_an_image_is(#[case] address: &str, #[case] source: Source) {
        assert_eq!(Source::of(address), source);
    }

    #[test]
    fn data_may_be_broken_over_lines() {
        assert_eq!(Source::written("SG\n k="), Some(b"Hi".to_vec()));
    }
}
