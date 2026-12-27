//! Fetching images from the web, only ever because the user asked.
//!
//! Asking tells the server that the mail was read, and from where. Nothing else is given away: no
//! cookies, no referrer, and the same name for every user.

use std::time::Duration;

use anyhow::{Context, Result};
use ureq::Agent;

/// How long one image may take, redirects included.
const PATIENCE: Duration = Duration::from_secs(8);

/// The most bytes an image may have.
const LARGEST: u64 = 20 * 1024 * 1024;

/// The formats nitidus reads, so that a server with a choice sends one of them.
const FORMATS: &str = "image/png, image/jpeg, image/gif, image/webp";

/// The bytes of the image at `url`.
pub fn fetch_image(url: &str) -> Result<Vec<u8>> {
    let config = Agent::config_builder()
        .timeout_global(Some(PATIENCE))
        .user_agent("nitidus")
        .accept(FORMATS)
        .build();
    let request = Agent::new_with_config(config).get(url);
    let mut response = request.call().context("fetch an image")?;
    let body = response.body_mut().with_config().limit(LARGEST);
    body.read_to_vec().context("read an image")
}
