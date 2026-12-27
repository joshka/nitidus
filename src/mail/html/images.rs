//! The images of a page: what each asks for, and marks that keep their places while it is laid out.
//!
//! `html2text` lays images out as their words. An image that will be drawn gets a one-character
//! mark for words instead, which is found again in the lines that come out.

use html2text::{Element, Handle, RcDom};

use super::Run;

/// The mark of the first image; the next has the character after it. Private-use characters, which
/// mail has no reason to hold, and past those [links](crate::ui::reader) are marked with.
const MARK: u32 = 0xF_1000;

/// The most images shown in one page.
const MOST: usize = 500;

/// An `<img>`, as written.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Tag {
    /// What its `src` says.
    pub address: String,

    /// The words standing in for it, empty when there are none.
    pub words: String,

    /// How wide the page wants it, in CSS pixels.
    pub width: Option<u32>,

    /// How tall the page wants it, in CSS pixels.
    pub height: Option<u32>,
}

/// How an image is shown.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Showing {
    /// As the page's own words for it, if it has any.
    AsWritten,

    /// As these words.
    Words(String),

    /// As itself, drawn where its [`Run`] is.
    Drawn,
}

/// Every image in `html`, in order.
pub fn tags(html: &str) -> Vec<Tag> {
    if !html.contains("<img") && !html.contains("<IMG") {
        return Vec::new();
    }
    let page = html2text::config::rich().parse_html(html.as_bytes());
    let page = page.map_or_default(|page| elements(&page));
    page.iter().map(tag).collect()
}

/// Gives the images of `page` the words or marks `showing` asks for, in order.
pub fn label(page: &RcDom, showing: &[Showing]) {
    if showing.is_empty() {
        return;
    }
    for (index, (image, showing)) in elements(page).iter().zip(showing).enumerate() {
        match showing {
            Showing::AsWritten => {}
            Showing::Words(words) => set_words(image, words),
            Showing::Drawn => set_words(image, &mark(index)),
        }
    }
}

/// `run` cut at the marks in it, each becoming a run of its own that names its image.
pub fn split(run: Run) -> Vec<Run> {
    if !run.text.contains(|c| marked(c).is_some()) {
        return vec![run];
    }
    let mut runs = Vec::new();
    let mut words = String::new();
    let piece = |text: String, image| Run {
        text,
        image,
        ..run.clone()
    };
    for c in run.text.chars() {
        let Some(image) = marked(c) else {
            words.push(c);
            continue;
        };
        if !words.is_empty() {
            runs.push(piece(std::mem::take(&mut words), None));
        }
        runs.push(piece(String::new(), Some(image)));
    }
    if !words.is_empty() {
        runs.push(piece(words, None));
    }
    runs
}

/// The mark of the image at `index`.
fn mark(index: usize) -> String {
    let code = u32::try_from(index).ok().map(|index| MARK + index);
    code.and_then(char::from_u32).map_or_default(String::from)
}

/// The image `c` marks the place of.
fn marked(c: char) -> Option<usize> {
    let index = u32::from(c).checked_sub(MARK)?;
    usize::try_from(index).ok().filter(|&index| index < MOST)
}

/// The first `<img>` elements of `page`, in order. Walked without recursion, as mail can nest as
/// deep as it likes.
fn elements(page: &RcDom) -> Vec<Handle> {
    let mut found = Vec::new();
    let mut left = vec![Handle::clone(&page.document)];
    while let Some(node) = left.pop() {
        left.extend(node.children.borrow().iter().rev().cloned());
        if matches!(&node.data, Element { name, .. } if &*name.local == "img") {
            found.push(node);
        }
    }
    found.truncate(MOST);
    found
}

/// What an `<img>` element says.
fn tag(image: &Handle) -> Tag {
    let pixels = |text: String| {
        let digits = text.trim().trim_end_matches("px");
        digits.parse().ok()
    };
    Tag {
        address: attribute(image, "src").map_or_default(|address| address.trim().to_owned()),
        words: attribute(image, "alt").unwrap_or_default(),
        width: attribute(image, "width").and_then(pixels),
        height: attribute(image, "height").and_then(pixels),
    }
}

/// The attribute called `name`, when the element has it.
fn attribute(element: &Handle, name: &str) -> Option<String> {
    let Element { attrs, .. } = &element.data else {
        return None;
    };
    let attributes = attrs.borrow();
    let mut attributes = attributes.iter();
    let attribute = attributes.find(|attribute| &*attribute.name.local == name)?;
    Some(attribute.value.to_string())
}

/// Makes `words` the only ones standing in for an image. One without a `src` is never laid out.
fn set_words(image: &Handle, words: &str) {
    let Element { attrs, .. } = &image.data else {
        return;
    };
    let mut attributes = attrs.borrow_mut();
    attributes.retain(|attribute| &*attribute.name.local != "alt");
    let mut like = attributes.iter();
    let source = like.find(|attribute| &*attribute.name.local == "src");
    if let Some(mut alt) = source.cloned() {
        alt.name.local = "alt".into();
        alt.value = words.into();
        attributes.push(alt);
    }
}

#[cfg(test)]
mod tests {
    use super::super::lines;
    use super::*;

    /// The text of each line of `html`, with `[n]` where image `n` goes.
    fn shown(html: &str, showing: &[Showing]) -> Vec<String> {
        let text = |run: &Run| {
            run.image
                .map_or_else(|| run.text.clone(), |n| format!("[{n}]"))
        };
        let lines = lines(html, 40, showing);
        lines
            .iter()
            .map(|line| line.iter().map(text).collect())
            .collect()
    }

    #[test]
    fn an_image_says_what_it_asks_for() {
        let html = "<p><img src=' cid:a ' alt='A cat' width=40 height='30px'><IMG SRC=b.png></p>";

        let cat = Tag {
            address: "cid:a".to_owned(),
            words: "A cat".to_owned(),
            width: Some(40),
            height: Some(30),
        };
        let other = Tag {
            address: "b.png".to_owned(),
            ..Tag::default()
        };
        assert_eq!(tags(html), [cat, other]);
    }

    #[test]
    fn each_image_keeps_its_place_or_its_words() {
        let html = "<p>One <img src=a> two</p><p><img src=b><img src=c alt=sea></p>";
        let showing = [
            Showing::Drawn,
            Showing::Words("a hill".to_owned()),
            Showing::AsWritten,
        ];

        assert_eq!(shown(html, &showing), ["One [0] two", "", "a hillsea"]);
    }

    #[test]
    fn an_image_the_page_hides_has_no_place() {
        let html = "<p>Hi</p><div style='display:none'><img src=a></div><img src=b>";

        let shown = shown(html, &[Showing::Drawn, Showing::Drawn]);

        assert_eq!(shown, ["Hi", "", "[1]"]);
    }
}
