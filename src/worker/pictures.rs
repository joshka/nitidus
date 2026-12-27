//! Getting the images of a message: those that came with it, and those on the web.

use std::collections::HashMap;
use std::thread;

use anyhow::Result;
use image::DynamicImage;

use crate::mail::{MailClient, MessageRef, Source};
use crate::{picture, web};

/// How many images are fetched from the web at once.
const AT_ONCE: usize = 6;

/// An image to get, by its place among the message's images.
pub type Wanted = (usize, Source);

/// An image that was got, by the same place.
pub type Arrived = (usize, DynamicImage);

/// Those of `wanted` that came with `message`.
///
/// # Errors
///
/// Only when the message can't be read. An image that isn't one is left out.
pub fn here(
    client: &mut MailClient,
    message: &MessageRef,
    wanted: Vec<Wanted>,
) -> Result<Vec<Arrived>> {
    let parts = parts_of(client, message, &wanted)?;
    let decoded = wanted.into_iter().filter_map(|(index, source)| {
        let image = match source {
            Source::Written(data) => picture::decode(&Source::written(&data)?),
            Source::Embedded { content_id, .. } => picture::decode(parts.get(&content_id)?),
            Source::Remote(_) | Source::Unknown => None,
        };
        Some((index, image?))
    });
    Ok(decoded.collect())
}

/// What the parts of `message` in `wanted` hold, by content id. Their ids are looked up when any is
/// missing.
fn parts_of(
    client: &mut MailClient,
    message: &MessageRef,
    wanted: &[Wanted],
) -> Result<HashMap<String, Vec<u8>>> {
    let mut parts: Vec<_> = wanted.iter().filter_map(embedded).collect();
    if parts.iter().any(|(part, _)| part.is_none()) {
        let listed = client.list_embedded(message)?;
        for (part, content_id) in &mut parts {
            let mut listed = listed.iter();
            let named = listed.find(|(_, named)| named == content_id);
            *part = named.map(|(id, _)| id.clone());
        }
    }
    let ids: Vec<&str> = parts
        .iter()
        .filter_map(|(part, _)| part.as_deref())
        .collect();
    if ids.is_empty() {
        return Ok(HashMap::new());
    }
    let read: HashMap<String, Vec<u8>> = client.read_parts(message, &ids)?.into_iter().collect();
    let named = parts.iter().filter_map(|(part, content_id)| {
        let bytes = read.get(part.as_ref()?)?;
        Some(((*content_id).to_owned(), bytes.clone()))
    });
    Ok(named.collect())
}

/// The part an image is in, where it is known, and its content id.
fn embedded((_, source): &Wanted) -> Option<(Option<String>, &str)> {
    match source {
        Source::Embedded { content_id, part } => Some((part.clone(), content_id)),
        Source::Written(_) | Source::Remote(_) | Source::Unknown => None,
    }
}

/// Those of `wanted` that a web server gave, a few asked for at once.
pub fn remote(wanted: &[Wanted]) -> Vec<Arrived> {
    let fetch = |(index, source): &Wanted| {
        let Source::Remote(url) = source else {
            return None;
        };
        let bytes = web::fetch_image(url).ok()?;
        Some((*index, picture::decode(&bytes)?))
    };
    let share = wanted.len().div_ceil(AT_ONCE).max(1);
    thread::scope(|scope| {
        let fetch_all = |wanted: &[Wanted]| wanted.iter().filter_map(fetch).collect::<Vec<_>>();
        let threads: Vec<_> = wanted
            .chunks(share)
            .map(|wanted| scope.spawn(move || fetch_all(wanted)))
            .collect();
        threads
            .into_iter()
            .flat_map(|thread| thread.join().unwrap_or_default())
            .collect()
    })
}

#[cfg(test)]
mod tests {
    use tempfile::TempDir;

    use super::*;
    use crate::demo::{self, Store};
    use crate::mail::{Image, PageQuery};

    #[test]
    fn an_image_that_came_along_is_found_with_or_without_the_id_of_its_part() {
        let (_dir, mut client, message) = newsletter();
        let read = client.read_message(&message).expect("the message");
        let chart = read.images().into_iter().find(Image::is_here);
        let known = chart.expect("the chart").source;
        let unknown = Source::of("cid:chart@digest.test");

        let wanted = vec![(1, known.clone()), (4, unknown.clone())];
        let arrived = here(&mut client, &message, wanted).expect("the images");

        assert_ne!(known, unknown);
        let sizes = arrived.iter().map(|(at, image)| (*at, image.width()));
        assert_eq!(sizes.collect::<Vec<_>>(), [(1, 560), (4, 560)]);
    }

    /// The demo's newsletter, and a client to read it with.
    fn newsletter() -> (TempDir, MailClient, MessageRef) {
        let dir = tempfile::tempdir().expect("a temporary directory");
        let config = demo::create(dir.path(), Store::Maildir).expect("the demo");
        let mut client = MailClient::new(vec![config], Some("work".into()));
        let query = PageQuery {
            size: 200,
            ..PageQuery::first("INBOX".into(), None)
        };
        let page = client.list_envelopes(&query).expect("the inbox");
        let mut envelopes = page.envelopes.into_iter();
        let newsletter = envelopes
            .find(|envelope| envelope.message_id.as_deref() == Some("digest-41@nitidus.test"));
        let message = MessageRef {
            mailbox: "INBOX".into(),
            id: newsletter.expect("the newsletter").id,
        };
        (dir, client, message)
    }
}
