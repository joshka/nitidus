//! Reading beyond the text: attachments, links, the HTML in a browser, and the raw source.

use std::path::Path;

use ratatui::crossterm::event::KeyEvent;

use super::App;
use super::action::ReadAction;
use super::overlay::{ConfirmFor, Overlay, PickFor, PromptFor};
use crate::mail::{ComposeKind, Draft, Suggestion, Template, suggestions};
use crate::system;
use crate::ui::overlay::{Confirm, Outcome, Picker, Prompt};
use crate::worker::{AfterDownload, Download, Request};

impl App {
    /// Performs a reading action on the selected message.
    pub(super) fn read(&mut self, action: ReadAction) {
        match action {
            ReadAction::OpenAttachments => self.attachments(AfterDownload::Open),
            ReadAction::SaveAttachments => self.attachments(AfterDownload::Report),
            ReadAction::Suggested => self.act_on_message(),
            ReadAction::Unsubscribe => self.confirm_unsubscribe(),
            ReadAction::Links => self.pick_link(),
            ReadAction::Link(number) => self.open_link(number),
            ReadAction::Browser => self.open_html(),
            ReadAction::Source => self.toggle_source(),
            ReadAction::Find => self.prompt_find(),
            ReadAction::Conversation => self.toggle_conversation(),
            ReadAction::Drawer => self.open_drawer(),
            ReadAction::Copy => self.open_copy(),
            ReadAction::Scroll(movement) => self.reader.nudge(movement),
        }
    }

    /// Opens or keeps the attachments, asking which when there are several.
    fn attachments(&mut self, then: AfterDownload) {
        let named = self
            .reader
            .message()
            .map_or_default(crate::mail::Message::attachment_ids);
        if named.len() < 2 {
            self.download(None, then);
            return;
        }
        let verb = match then {
            AfterDownload::Open => "Open",
            AfterDownload::Report => "Save",
        };
        let all = (format!("All {}", named.len()), None);
        let each = named.into_iter().map(|(name, id)| (name, Some(id)));
        let items = match then {
            AfterDownload::Open => each.collect(),
            AfterDownload::Report => std::iter::once(all).chain(each).collect(),
        };
        let picker = Picker::new(format!("{verb} which attachment?"), items);
        self.overlay = Some(Overlay::Attachment(picker, then));
    }

    /// A key for the picker of attachments.
    pub(super) fn on_attachment_key(
        &mut self,
        mut picker: Picker<Option<String>>,
        then: AfterDownload,
        key: KeyEvent,
    ) {
        match picker.handle(key) {
            Outcome::Open => self.overlay = Some(Overlay::Attachment(picker, then)),
            Outcome::Cancelled => {}
            Outcome::Done(only) => self.download(only, then),
        }
    }

    /// Writes `only` one attachment, or all, to a scratch directory to open or to downloads to
    /// keep.
    fn download(&mut self, only: Option<String>, then: AfterDownload) {
        let Some(message) = self.current_message() else {
            return;
        };
        let dir = match then {
            AfterDownload::Open => system::scratch_dir(&message.id),
            AfterDownload::Report => Ok(system::downloads_dir()),
        };
        match dir {
            Ok(dir) => self.request(
                "Fetching attachments",
                Request::Download(Download {
                    message,
                    only,
                    dir,
                    then,
                }),
            ),
            Err(error) => self.error(format!("{error:#}")),
        }
    }

    /// Attachments were written: open one (picking when there are several), or say where.
    pub(super) fn downloaded(&mut self, paths: Vec<String>, then: AfterDownload) {
        match (then, paths.as_slice()) {
            (_, []) => self.error("No attachments"),
            (AfterDownload::Report, [first, ..]) => self.report_saved(paths.len(), first),
            (AfterDownload::Open, [only]) => self.open_target(only),
            (AfterDownload::Open, _) => self.pick_file(paths),
        }
    }

    /// Says how many attachments were saved, and where.
    fn report_saved(&mut self, count: usize, first: &str) {
        let dir = Path::new(first)
            .parent()
            .map_or_default(|dir| dir.display().to_string());
        self.info(format!("Saved {count} attachment(s) to {dir}"));
    }

    /// Asks which downloaded file to open.
    fn pick_file(&mut self, paths: Vec<String>) {
        let name = |path: &String| {
            Path::new(path)
                .file_name()
                .map_or_else(|| path.clone(), |name| name.to_string_lossy().into_owned())
        };
        let items = paths.into_iter().map(|path| (name(&path), path)).collect();
        self.overlay = Some(Overlay::Picker(
            Picker::new("Open attachment", items),
            PickFor::File,
        ));
    }

    /// Opens the link numbered `number` in the body.
    fn open_link(&mut self, number: u8) {
        let links = self
            .reader
            .message()
            .map_or_default(crate::mail::Message::links);
        match usize::from(number)
            .checked_sub(1)
            .and_then(|index| links.get(index))
        {
            Some(link) => self.open_target(link),
            None => self.error(format!("No link {number} in this message")),
        }
    }

    /// Asks for the answer to an invitation, copies the message's code, or opens the page it is
    /// about.
    fn act_on_message(&mut self) {
        let suggested = self.reader.message().map_or_default(suggestions);
        match suggested.first() {
            Some(Suggestion::Answer) => self.overlay = Some(Overlay::Answer),
            Some(Suggestion::CopyCode(code)) => match system::copy(code) {
                Ok(()) => self.info(format!("Copied {code}")),
                Err(error) => self.error(format!("{error:#}")),
            },
            Some(Suggestion::Open { url, .. }) => self.open_target(url),
            Some(Suggestion::Unsubscribe(_)) | None => {
                self.error("Nothing to copy or open here");
            }
        }
    }

    /// Asks before opening the unsubscribe page, naming the site it is on.
    fn confirm_unsubscribe(&mut self) {
        let suggested = self.reader.message().map_or_default(suggestions);
        let link = suggested
            .into_iter()
            .find_map(|suggestion| match suggestion {
                Suggestion::Unsubscribe(link) => Some(link),
                Suggestion::Answer | Suggestion::CopyCode(_) | Suggestion::Open { .. } => None,
            });
        let Some(link) = link else {
            self.error("No unsubscribe link in this message");
            return;
        };
        let question = if let Some(address) = link.strip_prefix("mailto:") {
            let address = address.split('?').next().unwrap_or_default();
            format!("Write to {address} to unsubscribe?")
        } else {
            let site = link.split('/').nth(2).unwrap_or(&link);
            format!("Open {site} to unsubscribe?")
        };
        self.overlay = Some(Overlay::Confirm(
            Confirm::new(question),
            ConfirmFor::Unsubscribe(link),
        ));
    }

    /// Ends a subscription the way its link says: a page to open, or a message to send.
    pub(super) fn unsubscribe(&mut self, link: &str) {
        match link.strip_prefix("mailto:") {
            Some(mailto) => self.send_soon(Box::new(unsubscribe_draft(mailto))),
            None => self.open_target(link),
        }
    }

    /// Asks what to find in the message, starting from what was last looked for.
    fn prompt_find(&mut self) {
        let before = self.reader.finding().unwrap_or_default().to_owned();
        let prompt = Prompt::new(
            "Find in this message",
            before,
            "Enter again for the next one",
        );
        self.overlay = Some(Overlay::Prompt(prompt, PromptFor::Find));
    }

    /// Asks which of the message's links to open.
    fn pick_link(&mut self) {
        let links = self
            .reader
            .message()
            .map_or_default(crate::mail::Message::links);
        if links.is_empty() {
            self.error("No links in this message");
            return;
        }
        let items = (1..)
            .zip(links)
            .map(|(number, link): (usize, _)| (format!("{number}  {link}"), link))
            .collect();
        self.overlay = Some(Overlay::Picker(
            Picker::new("Open link", items),
            PickFor::Link,
        ));
    }

    /// Writes the HTML part to a file and opens it in the browser.
    fn open_html(&mut self) {
        let html = self
            .reader
            .message()
            .and_then(|message| Some((message.id.clone(), message.html.clone()?)));
        let Some((id, html)) = html else {
            self.error("No HTML part");
            return;
        };
        let path = std::env::temp_dir().join(format!("nitidus-{id}.html"));
        match std::fs::write(&path, html) {
            Ok(()) => self.open_target(&path.display().to_string()),
            Err(error) => self.error(format!("write {}: {error}", path.display())),
        }
    }

    /// Shows or hides the raw source, reading it the first time.
    fn toggle_source(&mut self) {
        let needs_reading = self.reader.toggle_source();
        if let Some(message) = self.current_message().filter(|_| needs_reading) {
            self.request("Reading source", Request::Source(message));
        }
    }

    /// Opens a file or URL with the system's opener.
    pub(super) fn open_target(&mut self, target: &str) {
        match system::open(target) {
            Ok(()) => self.info(format!("Opened {target}")),
            Err(error) => self.error(format!("{error:#}")),
        }
    }
}

/// The message a `mailto:` unsubscribe link asks for.
fn unsubscribe_draft(mailto: &str) -> Draft {
    let (address, query) = mailto.split_once('?').unwrap_or((mailto, ""));
    let subject = query.split('&').find_map(|pair| {
        let (name, value) = pair.split_once('=')?;
        name.eq_ignore_ascii_case("subject")
            .then(|| percent_decoded(value))
    });
    let mut draft = Draft::from_template(ComposeKind::New, Template::default());
    draft.to = vec![percent_decoded(address)];
    draft.subject = subject.unwrap_or_else(|| "unsubscribe".to_owned());
    draft
}

/// `text` with `%20` and the like decoded, and line breaks left out so it stays one header.
fn percent_decoded(text: &str) -> String {
    let mut bytes = Vec::with_capacity(text.len());
    let mut rest = text.as_bytes();
    while let Some((&first, after)) = rest.split_first() {
        let code = after.get(..2).and_then(|hex| std::str::from_utf8(hex).ok());
        let decoded = code.and_then(|hex| u8::from_str_radix(hex, 16).ok());
        if let (b'%', Some(byte)) = (first, decoded) {
            bytes.push(byte);
            rest = &after[2..];
        } else {
            bytes.push(first);
            rest = after;
        }
    }
    let text = String::from_utf8_lossy(&bytes);
    text.chars().filter(|c| !c.is_control()).collect()
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    #[rstest]
    #[case::bare("leave@x.test", "leave@x.test", "unsubscribe")]
    #[case::subject("leave@x.test?subject=Leave%20us", "leave@x.test", "Leave us")]
    #[case::no_header_slips_in(
        "a@x.test?subject=Hi%0D%0ABcc:b@x.test",
        "a@x.test",
        "HiBcc:b@x.test"
    )]
    #[case::stray_percent("a@x.test?subject=50%", "a@x.test", "50%")]
    fn an_unsubscribe_address_becomes_a_message(
        #[case] mailto: &str,
        #[case] to: &str,
        #[case] subject: &str,
    ) {
        let draft = unsubscribe_draft(mailto);

        assert_eq!(
            (draft.to, draft.subject),
            (vec![to.to_owned()], subject.to_owned())
        );
    }
}
