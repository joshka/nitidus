//! Reading the images a message carries for its HTML.

use anyhow::{Context, Result};
use serde::Deserialize;

use super::MailClient;
use crate::mail::MessageRef;

/// One part of the `attachment list` and `attachment download` answers.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Part {
    /// The id a download takes.
    id: String,

    /// What the HTML calls it.
    content_id: Option<String>,

    /// The file it was written to, once downloaded.
    path: Option<String>,
}

/// Those answers.
#[derive(Deserialize)]
struct Parts {
    /// The parts, those the HTML shows included.
    attachments: Vec<Part>,
}

impl MailClient {
    /// The ids and content ids of the parts of `message`, for one kept without them.
    pub fn list_embedded(&mut self, message: &MessageRef) -> Result<Vec<(String, String)>> {
        let argv = [
            "attachment",
            "list",
            "--inline",
            "-m",
            &message.mailbox,
            "--",
            &message.id,
        ];
        let listed: Parts = self.run(argv)?.decode()?;
        let named = listed.attachments.into_iter();
        Ok(named
            .filter_map(|part| Some((part.id, part.content_id?)))
            .collect())
    }

    /// What the parts `ids` of `message` hold, each with its id. They are fetched together, as most
    /// backends fetch the whole message each time.
    pub fn read_parts(
        &mut self,
        message: &MessageRef,
        ids: &[&str],
    ) -> Result<Vec<(String, Vec<u8>)>> {
        let dir = tempfile::tempdir().context("create a temporary directory")?;
        let path = dir.path().to_str().context("a path that is not UTF-8")?;
        let argv = [
            "attachment",
            "download",
            "-m",
            &message.mailbox,
            "-d",
            path,
            "--",
            &message.id,
        ];
        let argv = argv.into_iter().chain(ids.iter().copied());
        let written: Parts = self.run(argv)?.decode()?;
        let read = |part: Part| {
            let bytes = std::fs::read(part.path?).ok()?;
            Some((part.id, bytes))
        };
        Ok(written.attachments.into_iter().filter_map(read).collect())
    }
}
