//! Replying from under the message. The reply's recipients and quote are asked for as the box
//! opens and arrive while the words are typed; when they don't, the words stay in the box.

use ratatui::crossterm::event::KeyEvent;

use super::action::DraftAction;
use super::overlay::Overlay;
use super::{App, Awaiting};
use crate::mail::{ComposeKind, Draft, Envelope, MessageRef, ReplyScope};
use crate::store::KeptDraft;
use crate::ui::composer::Composer;
use crate::ui::overlay::{Finish, Outcome, ReplyBox};

/// A reply being typed under its message.
pub struct QuickReply {
    /// The words.
    pub field: ReplyBox,

    /// The message it answers.
    source: MessageRef,

    /// The draft the words go into.
    draft: Template,

    /// What to do once the draft is there, when that was asked for before.
    finish: Option<Finish>,
}

/// The draft of a quick reply, before its words.
enum Template {
    /// Asked for.
    Asked,

    /// Asked for in vain; finishing asks again.
    Failed,

    /// Here.
    Ready(Box<Draft>),
}

impl QuickReply {
    /// The draft with the words in it, once it is here and there are any.
    fn written(&self) -> Option<Draft> {
        let words = self.field.words();
        let Template::Ready(draft) = &self.draft else {
            return None;
        };
        let mut draft = Draft::clone(draft);
        draft.begin_with(&words);
        (!words.is_empty()).then_some(draft)
    }
}

impl App {
    /// Opens a box for replying to the selected message's sender.
    pub(super) fn quick_reply(&mut self) {
        let Some(source) = self.current_message() else {
            return;
        };
        let to = self.list.current().map(Envelope::sender);
        let field = ReplyBox::new(to.unwrap_or_default());
        self.ask_for_reply(source.clone());
        self.overlay = Some(Overlay::QuickReply(Box::new(QuickReply {
            field,
            source,
            draft: Template::Asked,
            finish: None,
        })));
    }

    /// Asks for the draft of a reply to `source`.
    fn ask_for_reply(&mut self, source: MessageRef) {
        let scope = ReplyScope::Sender;
        let ticket = self.ask_for_draft(ComposeKind::Reply { source, scope });
        self.awaiting.insert(ticket, Awaiting::QuickReply);
    }

    /// A key for the reply box.
    pub(super) fn on_quick_reply_key(&mut self, mut reply: Box<QuickReply>, key: KeyEvent) {
        match reply.field.handle(key) {
            Outcome::Open => self.hold_reply(reply),
            Outcome::Cancelled => self.keep_draft(),
            Outcome::Done(_) if reply.field.words().is_empty() => {
                self.info("Nothing written yet");
                self.hold_reply(reply);
            }
            Outcome::Done(finish) => {
                reply.finish = Some(finish);
                self.finish_reply(reply);
            }
        }
    }

    /// Leaves the box open, and keeps what it holds in case nitidus stops.
    fn hold_reply(&mut self, reply: Box<QuickReply>) {
        if let Some(draft) = reply.written() {
            let unparsed = None;
            let kept = self.boxes.store.keep_draft(&KeptDraft { draft, unparsed });
            self.boxes.settle(kept);
        }
        self.overlay = Some(Overlay::QuickReply(reply));
    }

    /// Does what was asked with the reply, or waits for its draft with the box open.
    fn finish_reply(&mut self, mut reply: Box<QuickReply>) {
        let (Some(finish), Some(draft)) = (reply.finish, reply.written()) else {
            if matches!(reply.draft, Template::Failed) {
                reply.draft = Template::Asked;
                self.ask_for_reply(reply.source.clone());
            }
            self.hold_reply(reply);
            return;
        };
        self.drafting.reopen(Composer::new(draft));
        self.keep_draft();
        match finish {
            Finish::Send => self.draft_action(DraftAction::Send),
            Finish::Edit => self.draft_action(DraftAction::Edit),
            Finish::Review => {}
        }
    }

    /// The draft of a quick reply arrived; one whose box has closed is dropped.
    pub(super) fn reply_ready(&mut self, draft: Draft) {
        if let Some(mut reply) = self.take_reply(|reply| draft.kind.source() == Some(&reply.source))
        {
            reply.draft = Template::Ready(Box::new(draft));
            self.finish_reply(reply);
        }
    }

    /// The draft of a quick reply could not be made; the box stays, to try again from.
    pub(super) fn reply_failed(&mut self) {
        if let Some(mut reply) = self.take_reply(|_| true) {
            reply.draft = Template::Failed;
            reply.finish = None;
            self.overlay = Some(Overlay::QuickReply(reply));
        }
    }

    /// Takes the open reply box, when there is one and it is `wanted`.
    fn take_reply(&mut self, wanted: impl Fn(&QuickReply) -> bool) -> Option<Box<QuickReply>> {
        let open = self
            .overlay
            .take_if(|overlay| matches!(overlay, Overlay::QuickReply(reply) if wanted(reply)));
        match open {
            Some(Overlay::QuickReply(reply)) => Some(reply),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use ratatui::crossterm::event::{KeyCode, KeyModifiers};

    use super::super::tests::{app, press, settings, settle, spec};
    use super::*;

    /// Presses Control and `c`.
    fn control(app: &mut App, c: char) {
        app.on_key(KeyEvent::new(KeyCode::Char(c), KeyModifiers::CONTROL));
    }

    /// The body of the draft under review.
    fn body(app: &App) -> Option<String> {
        app.drafting.composer().map(|c| c.draft.body.clone())
    }

    #[test]
    fn a_reply_typed_before_its_draft_is_here_goes_out_with_the_quote() {
        let (_dir, mut app) = app();

        app.on_key(KeyEvent::from(KeyCode::Char('Q')));
        for c in "Yes!".chars() {
            app.on_key(KeyEvent::from(KeyCode::Char(c)));
        }
        control(&mut app, 's');
        let waiting = app.overlay.is_some();
        settle(&mut app);

        assert_eq!(
            (waiting, app.overlay.is_none(), body(&app)),
            (true, true, None)
        );
        press(&mut app, "u");
        let body = body(&app).expect("the reply, taken back");
        assert!(
            body.starts_with("Yes!\n\n") && body.contains("\n> "),
            "{body}"
        );
    }

    #[test]
    fn esc_shows_what_was_typed_for_review() {
        let (_dir, mut app) = app();

        press(&mut app, "QYes");
        app.on_key(KeyEvent::from(KeyCode::Esc));

        assert!(body(&app).is_some_and(|body| body.starts_with("Yes\n")));
    }

    #[test]
    fn a_failed_draft_leaves_the_words_and_is_asked_for_again() {
        let (_dir, mut app) = app();
        press(&mut app, "QYes");

        app.reply_failed();
        control(&mut app, 's');
        let asked_again = app.overlay.is_some() && !app.pending.is_empty();
        settle(&mut app);

        assert_eq!((asked_again, app.overlay.is_none()), (true, true));
    }

    #[test]
    fn a_draft_that_comes_after_the_box_closed_opens_nothing() {
        let (_dir, mut app) = app();

        app.on_key(KeyEvent::from(KeyCode::Char('Q')));
        app.on_key(KeyEvent::from(KeyCode::Esc));
        settle(&mut app);

        assert!(!app.drafting.is_open() && app.overlay.is_none());
    }

    #[test]
    fn words_in_the_box_when_a_run_ends_are_there_in_the_next() {
        let (dir, mut app) = app();
        press(&mut app, "QYes");
        drop(app);

        let config = dir.path().join("config.toml");
        let mut again = App::new(&spec(config), settings(), None);
        settle(&mut again);

        assert!(body(&again).is_some_and(|body| body.starts_with("Yes\n")));
    }
}
