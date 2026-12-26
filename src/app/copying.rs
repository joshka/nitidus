//! Copying part of a message: `Y`, then which part. A panel lists the parts this message has.

use ratatui::crossterm::event::{KeyCode, KeyEvent};

use super::App;
use super::overlay::{Overlay, PickFor};
use crate::mail::Message;
use crate::system;
use crate::ui::hints::HintPanel;
use crate::ui::overlay::Picker;

/// The width HTML is laid out to when it is copied as text.
const TEXT_WIDTH: usize = 78;

/// A part of a message that can be copied.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Part {
    /// The key that copies it.
    key: char,

    /// What it is called.
    name: &'static str,

    /// What there is to copy; more than one asks which.
    texts: Vec<String>,
}

impl App {
    /// Shows what of the message can be copied, and waits for a key.
    pub(super) fn open_copy(&mut self) {
        if self.reader.message().is_some() {
            self.overlay = Some(Overlay::Copy);
        } else {
            self.error("No message to copy from");
        }
    }

    /// The panel listing the parts.
    pub(super) fn copy_panel(&self) -> HintPanel {
        let parts = self.reader.message().map_or_default(parts);
        HintPanel {
            title: "Copy",
            hints: parts
                .into_iter()
                .map(|part| (part.key, part.name.to_owned()))
                .collect(),
        }
    }

    /// Copies the part `key` names, asking which when there are several; any other key only closes
    /// the panel.
    pub(super) fn on_copy_key(&mut self, key: KeyEvent) {
        let parts = self.reader.message().map_or_default(parts);
        let chosen = parts
            .into_iter()
            .find(|part| KeyCode::Char(part.key) == key.code);
        let Some(Part { name, texts, .. }) = chosen else {
            return;
        };
        if let [only] = texts.as_slice() {
            self.copy(name, only);
        } else {
            let items = texts.into_iter().map(|text| (text.clone(), text)).collect();
            let picker = Picker::new(format!("Copy which {name}?"), items);
            self.overlay = Some(Overlay::Picker(picker, PickFor::Copy(name)));
        }
    }

    /// Copies `text`, saying `name` of it was.
    pub(super) fn copy(&mut self, name: &str, text: &str) {
        match system::copy(text) {
            Ok(()) => self.info(format!("Copied the {name}")),
            Err(error) => self.error(format!("{error:#}")),
        }
    }
}

/// The parts `message` has, in the order the panel lists them.
fn parts(message: &Message) -> Vec<Part> {
    let headers = &message.headers;
    let senders = headers.from.iter().map(|from| from.email.clone());
    let all = [
        ('t', "text", vec![message.body(TEXT_WIDTH)]),
        ('s', "subject", headers.subject.iter().cloned().collect()),
        ('f', "sender", senders.collect()),
        ('l', "link", message.links()),
        (
            'i',
            "message id",
            headers.message_id.iter().cloned().collect(),
        ),
    ];
    all.into_iter()
        .map(|(key, name, texts)| Part { key, name, texts })
        .filter(|part| part.texts.iter().any(|text| !text.trim().is_empty()))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::super::tests::{app, press};
    use super::*;
    use crate::mail::fixtures::message;

    #[test]
    fn only_the_parts_a_message_has_are_offered() {
        let message = message("1", "Plans", "See https://a.test/1 and https://b.test/2");

        let offered: Vec<(char, Vec<String>)> = parts(&message)
            .into_iter()
            .map(|part| (part.key, part.texts))
            .collect();

        let texts = |texts: &[&str]| texts.iter().map(|&text| text.to_owned()).collect();
        assert_eq!(
            offered,
            [
                ('t', texts(&["See https://a.test/1 and https://b.test/2"])),
                ('s', texts(&["Plans"])),
                ('f', texts(&["ada@x.test"])),
                ('l', texts(&["https://a.test/1", "https://b.test/2"])),
            ]
        );
    }

    #[test]
    fn another_key_only_closes_the_panel() {
        let (_dir, mut app) = app();

        press(&mut app, "Y");
        let opened = matches!(app.overlay, Some(Overlay::Copy));
        press(&mut app, "a");

        assert_eq!(
            (opened, app.overlay.is_none(), app.notice.is_none()),
            (true, true, true)
        );
    }
}
