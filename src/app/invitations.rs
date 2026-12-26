//! Answering an invitation: `.`, then yes, maybe or no. The answer goes out as any message does, so
//! it can be taken back.

use ratatui::crossterm::event::{KeyCode, KeyEvent};

use super::App;
use crate::mail::{Answer, Draft};
use crate::ui::hints::HintPanel;

/// The key of each answer, and how the panel says it.
const ANSWERS: [(char, &str, Answer); 3] = [
    ('y', "yes", Answer::Yes),
    ('m', "maybe", Answer::Maybe),
    ('n', "no", Answer::No),
];

/// The panel listing the answers.
pub fn answer_panel() -> HintPanel {
    let hints = ANSWERS.iter().map(|&(key, name, _)| (key, name.to_owned()));
    HintPanel {
        title: "Are you coming?",
        hints: hints.collect(),
    }
}

impl App {
    /// Sends the answer `key` names; any other key only closes the panel.
    pub(super) fn on_answer_key(&mut self, key: KeyEvent) {
        let chosen = ANSWERS
            .iter()
            .find(|&&(answer, ..)| KeyCode::Char(answer) == key.code);
        if let Some(&(.., answer)) = chosen {
            self.answer_invitation(answer);
        }
    }

    /// Sends `answer` to the organizer of the event the message invites to.
    fn answer_invitation(&mut self, answer: Answer) {
        let source = self.current_message();
        let message = self.reader.message();
        let draft = message
            .zip(source)
            .and_then(|(message, source)| Draft::answering(message, source, answer));
        match draft {
            Some(draft) => self.send_soon(Box::new(draft)),
            None => self.error("No invitation to answer here"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::overlay::Overlay;
    use super::super::tests::{app, press, screen};
    use super::*;

    /// Opens the demo's invitation.
    fn open_invitation(app: &mut App) {
        for _ in 0..app.list.len() {
            let current = app.list.current();
            if current.is_some_and(|row| row.subject_or_placeholder().starts_with("Invitation")) {
                return;
            }
            press(app, "j");
        }
        panic!("no invitation in the list");
    }

    #[test]
    fn yes_goes_to_the_organizer_and_can_be_taken_back() {
        let (_dir, mut app) = app();
        open_invitation(&mut app);

        press(&mut app, ".");
        let asked = matches!(app.overlay, Some(Overlay::Answer));
        press(&mut app, "yu");

        let draft = &app.drafting.composer().expect("the answer").draft;
        assert_eq!(
            (asked, draft.to.as_slice(), draft.subject.as_str()),
            (
                true,
                ["Grace Hopper <grace@cobol.test>".to_owned()].as_slice(),
                "Accepted: Design review"
            )
        );
    }

    #[test]
    fn the_card_shows_the_event() {
        let (_dir, mut app) = app();
        open_invitation(&mut app);

        let screen = screen(&mut app);

        assert!(
            screen.contains("Fri, 19 Jun 2020  10:00 – 11:00") && screen.contains("Room 4 / video"),
            "{screen}"
        );
    }
}
