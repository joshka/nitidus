//! HTML bodies as text for a terminal: laid out at a width, without what the page hides.

mod images;

use html2text::config::{self, Config};
use html2text::render::{RichAnnotation, TaggedLine, TextDecorator};

pub use self::images::{Showing, Tag, tags};

/// The narrowest width HTML is laid out at, so a tiny pane still gets readable text.
const MIN_WIDTH: usize = 20;

/// The width links are collected at, wide enough not to split an address.
const LINKS_WIDTH: usize = 2000;

/// Characters newsletters pad their hidden preview text with, which show as nothing.
const INVISIBLE: [char; 6] = [
    '\u{AD}', '\u{34F}', '\u{200B}', '\u{200C}', '\u{200D}', '\u{FEFF}',
];

/// Text that looks one way throughout.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Run {
    /// The text.
    pub text: String,

    /// Where it links to.
    pub link: Option<String>,

    /// How it is set apart.
    pub looks: Vec<Look>,

    /// The image that goes here, by its place among the page's images. The run then has no text.
    pub image: Option<usize>,
}

/// One way text is set apart.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Look {
    /// Strong.
    Bold,

    /// Emphasized.
    Italic,

    /// Struck out.
    Struck,

    /// Code, or text whose spacing is kept.
    Code,

    /// The words standing in for an image.
    Image,
}

/// `html` laid out at `width`, a list of runs for each line. Headings start with `#`, quotes with
/// `>` and list items with `*`. `showing` says how each of its images is shown, in order; those
/// past its end are shown as their own words.
pub fn lines(html: &str, width: usize, showing: &[Showing]) -> Vec<Vec<Run>> {
    let laid_out = lay_out(html, width.max(MIN_WIDTH), showing);
    let lines = laid_out.map_or_else(
        |_| vec![vec![Run::plain(html)]],
        |lines| lines.iter().map(runs).collect(),
    );
    tidy(lines, |line| line.iter().all(Run::is_blank))
}

/// The lines `html2text` makes of `html`, with places left for the images shown.
fn lay_out(
    html: &str,
    width: usize,
    showing: &[Showing],
) -> Result<Vec<TaggedLine<Vec<RichAnnotation>>>, html2text::Error> {
    let config = shared(config::rich()).unicode_strikeout(false);
    let page = config.parse_html(html.as_bytes())?;
    images::label(&page, showing);
    let tree = config.dom_to_render_tree(&page)?;
    config.render_to_lines(tree, width)
}

/// `html` as plain text wrapped at `width`, its links as footnotes; the HTML itself when it can't
/// be laid out.
pub fn plain(html: &str, width: usize) -> String {
    let laid_out = shared(config::plain_no_decorate())
        .link_footnotes(true)
        .string_from_read(html.as_bytes(), width.max(MIN_WIDTH));
    let Ok(text) = laid_out else {
        return html.to_owned();
    };
    let lines = text.lines().map(str::trim_end).collect();
    tidy(lines, |line| is_blank(line)).join("\n")
}

/// Where `html` links to, in order, and its text outside those links, for addresses written out.
pub fn links(html: &str) -> (Vec<String>, String) {
    let mut links = Vec::new();
    let mut text = String::new();
    for line in lines(html, LINKS_WIDTH, &[]) {
        for run in line {
            match run.link {
                Some(link) => links.push(link),
                None => text.push_str(&run.text),
            }
        }
        text.push('\n');
    }
    (links, text)
}

/// What every layout has in common: tables place text without being drawn, what the page's CSS
/// hides stays hidden, and a table too wide to fit is stacked rather than refused.
fn shared<D: TextDecorator>(config: Config<D>) -> Config<D> {
    config
        .no_table_borders()
        .use_doc_css()
        .allow_width_overflow()
}

/// The runs of a line, without the spaces it is padded with.
fn runs(line: &TaggedLine<Vec<RichAnnotation>>) -> Vec<Run> {
    let mut runs: Vec<Run> = line
        .tagged_strings()
        .flat_map(|tagged| images::split(Run::new(&tagged.s, &tagged.tag)))
        .collect();
    while let Some(last) = runs.last_mut() {
        last.text.truncate(last.text.trim_end().len());
        if !last.text.is_empty() || last.image.is_some() {
            break;
        }
        runs.pop();
    }
    runs
}

/// `lines` without blank ones at either end, or more than one together.
fn tidy<T>(mut lines: Vec<T>, blank: impl Fn(&T) -> bool) -> Vec<T> {
    lines.dedup_by(|next, line| blank(next) && blank(line));
    if lines.last().is_some_and(&blank) {
        lines.pop();
    }
    if lines.first().is_some_and(&blank) {
        lines.remove(0);
    }
    lines
}

/// Whether `text` shows as nothing.
fn is_blank(text: &str) -> bool {
    text.chars()
        .all(|c| c.is_whitespace() || INVISIBLE.contains(&c))
}

impl Run {
    /// Text that is neither a link nor set apart.
    fn plain(text: &str) -> Self {
        Self::new(text, &[])
    }

    /// `text` as `annotations` describe it.
    fn new(text: &str, annotations: &[RichAnnotation]) -> Self {
        let link = annotations.iter().find_map(|annotation| {
            if let RichAnnotation::Link(url) = annotation {
                Some(url.clone())
            } else {
                None
            }
        });
        Self {
            text: text.to_owned(),
            link,
            looks: annotations.iter().filter_map(look).collect(),
            image: None,
        }
    }

    /// Whether it shows as nothing.
    fn is_blank(&self) -> bool {
        self.image.is_none() && is_blank(&self.text)
    }
}

/// How an annotation sets text apart. Colors are left out, as they are chosen for a white page.
fn look(annotation: &RichAnnotation) -> Option<Look> {
    let looks = [
        (matches!(annotation, RichAnnotation::Strong), Look::Bold),
        (matches!(annotation, RichAnnotation::Emphasis), Look::Italic),
        (
            matches!(annotation, RichAnnotation::Strikeout),
            Look::Struck,
        ),
        (
            matches!(
                annotation,
                RichAnnotation::Code | RichAnnotation::Preformat(_)
            ),
            Look::Code,
        ),
        (matches!(annotation, RichAnnotation::Image(_)), Look::Image),
    ];
    looks.into_iter().find_map(|(is, look)| is.then_some(look))
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    #[rstest]
    #[case::inline_style("<div style='display:none'>Preview</div><p>Hi</p>", "Hi")]
    #[case::stylesheet("<style>.x{display:none}</style><p class=x>Preview</p><p>Hi</p>", "Hi")]
    #[case::only_when_printed(
        "<style>@media print{.x{display:none}}</style><p class=x>Hi</p>",
        "Hi"
    )]
    #[case::layout_table("<table><tr><td>Hi</td></tr></table>", "Hi")]
    #[case::invisible_padding(
        "<p>Hi</p><p>&zwnj;&nbsp;&#847;</p><p>&nbsp;</p><p>Rae</p>",
        "Hi\n\nRae"
    )]
    fn a_page_reads_as_its_visible_text(#[case] html: &str, #[case] expected: &str) {
        assert_eq!(plain(html, 40), expected);
    }

    #[test]
    fn a_table_too_wide_to_fit_is_stacked() {
        let html = format!("<table><tr>{}</tr></table>", "<td>cell</td>".repeat(30));

        assert_eq!(plain(&html, 20).lines().count(), 30);
    }

    #[test]
    fn runs_keep_what_sets_text_apart() {
        let lines = lines(
            "<p>A <b>bold</b> <a href='https://a.test'>link</a></p>",
            40,
            &[],
        );

        let bold = Run {
            text: "bold".to_owned(),
            link: None,
            looks: vec![Look::Bold],
            image: None,
        };
        let link = Run {
            text: "link".to_owned(),
            link: Some("https://a.test".to_owned()),
            looks: Vec::new(),
            image: None,
        };
        assert_eq!(lines, [[Run::plain("A "), bold, Run::plain(" "), link]]);
    }
}
