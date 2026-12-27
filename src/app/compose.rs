//! Writing mail: starting a draft, the editor round trip, and sending or saving it.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use anyhow::{Context as _, Result, bail};
use jiff::Timestamp;
use ratatui::DefaultTerminal;
use ratatui::crossterm::event::KeyEvent;

use super::action::{ComposeAction, DraftAction};
use super::connection::Connection;
use super::overlay::{ConfirmFor, Overlay, PromptFor};
use super::recipients::Header;
use super::when::Waits;
use super::{App, Awaiting};
use crate::mail::{
    ComposeKind, Draft, FlagChange, Keyword, MessageRef, Receipt, ReplyScope, Role, Submit,
};
use crate::model::Change;
use crate::store::{Errand, KeptDraft};
use crate::ui::composer::Composer;
use crate::ui::movement::{Movement, Navigate};
use crate::ui::overlay::{Confirm, Outcome, Picker, Prompt};
use crate::worker::{Opening, Request, Ticket};
use crate::{system, terminal};

/// The least time an editor someone types in stays open.
const EDITED_BY_HAND: Duration = Duration::from_millis(300);

/// The draft being written.
#[derive(Default)]
pub struct Drafting {
    /// The draft under review, `None` when none is open.
    composer: Option<Composer>,

    /// Whether the loop should open the draft in the editor.
    edit_requested: bool,

    /// Editor text that failed to parse, kept so editing again loses nothing.
    unparsed: Option<String>,
}

impl Drafting {
    /// Whether a draft is open.
    pub fn is_open(&self) -> bool {
        self.composer.is_some()
    }

    /// The draft under review.
    pub fn composer(&self) -> Option<&Composer> {
        self.composer.as_ref()
    }

    /// Opens `composer` again, as when a send is taken back.
    pub fn reopen(&mut self, composer: Composer) {
        self.composer = Some(composer);
    }

    /// Scrolls the open draft, answering whether one is open.
    pub fn navigate(&mut self, movement: Movement) -> bool {
        self.composer
            .as_mut()
            .map(|composer| composer.navigate(movement))
            .is_some()
    }

    /// The draft under review, to change.
    pub fn draft_mut(&mut self) -> Option<&mut Draft> {
        self.composer.as_mut().map(|composer| &mut composer.draft)
    }

    /// Asks the loop to open the draft in the editor.
    pub fn request_edit(&mut self) {
        self.edit_requested = true;
    }

    /// Whether the editor was asked for.
    pub fn wants_edit(&self) -> bool {
        self.edit_requested
    }

    /// Whether the editor was asked for, clearing the request.
    pub fn take_edit_request(&mut self) -> bool {
        std::mem::take(&mut self.edit_requested)
    }
}

impl App {
    /// Starts a draft.
    pub(super) fn compose(&mut self, action: ComposeAction) {
        let kind = match action {
            ComposeAction::Scheduled => return self.list_scheduled(),
            ComposeAction::QuickReply => return self.quick_reply(),
            ComposeAction::New => Some(ComposeKind::New),
            ComposeAction::Reply => self.reply_kind(ReplyScope::Sender),
            ComposeAction::ReplyAll => self.reply_kind(ReplyScope::All),
            ComposeAction::Forward => self.current_message().map(ComposeKind::Forward),
            ComposeAction::EditDraft => self
                .current_message()
                .filter(|_| self.in_role(Role::Drafts))
                .map(ComposeKind::Draft),
        };
        if let Some(kind) = kind {
            let _untracked = self.ask_for_draft(kind);
        }
    }

    /// Asks for the template of a draft of `kind`, answering the ticket it comes with.
    pub(super) fn ask_for_draft(&mut self, kind: ComposeKind) -> Ticket {
        let answered = self.list.current().filter(|_| kind.source().is_some());
        let source = answered.cloned();
        let opening = Opening {
            kind,
            source: source.and_then(|mut envelope| {
                envelope.id = self.place_of(&envelope.id).id;
                self.boxes.message(&envelope)
            }),
            offline: self.connection == Connection::Down,
        };
        self.track("Preparing message", Request::Template(Box::new(opening)))
    }

    /// A reply to the selected message.
    fn reply_kind(&self, scope: ReplyScope) -> Option<ComposeKind> {
        self.current_message()
            .map(|source| ComposeKind::Reply { source, scope })
    }

    /// Acts on the draft under review.
    pub(super) fn draft_action(&mut self, action: DraftAction) {
        match action {
            DraftAction::Send => self.send_draft(),
            DraftAction::SendLater => self.pick_when(Waits::Draft),
            DraftAction::Save => self.save_draft(),
            DraftAction::Edit => self.drafting.request_edit(),
            DraftAction::Attach => self.prompt_attachment(),
            DraftAction::Detach => self.pick_detached(),
            DraftAction::From => self.pick_sender(),
            DraftAction::To => self.ask_recipients(Header::To),
            DraftAction::Cc => self.ask_recipients(Header::Cc),
            DraftAction::Bcc => self.ask_recipients(Header::Bcc),
            DraftAction::Discard => self.confirm_discard(),
        }
    }

    /// A template arrived: open it under review, then ask who a new message goes to, or open the
    /// editor.
    pub(super) fn draft_ready(&mut self, draft: Draft) {
        let unaddressed = draft.kind == ComposeKind::New && draft.to.is_empty();
        self.drafting.composer = Some(Composer::new(draft));
        if unaddressed {
            self.ask_recipients(Header::First);
        } else {
            self.drafting.request_edit();
            self.keep_draft();
        }
    }

    /// Keeps the open draft in the local copy, or forgets the last one when none is open.
    pub(super) fn keep_draft(&mut self) {
        let kept = match self.drafting.composer() {
            Some(composer) => self.boxes.store.keep_draft(&KeptDraft {
                draft: composer.draft.clone(),
                unparsed: self.drafting.unparsed.clone(),
            }),
            None => self.boxes.store.drop_draft(),
        };
        self.boxes.settle(kept);
    }

    /// Opens the draft an earlier run was closed on, if any.
    pub(super) fn reopen_left_draft(&mut self) {
        let left = self.boxes.store.left_draft();
        if let Some(left) = self.boxes.settle(left).flatten() {
            self.drafting.reopen(Composer::new(left.draft));
            self.drafting.unparsed = left.unparsed;
            self.info("Here is the message you were writing");
        }
    }

    /// Hands the terminal to the editor and back; a draft that won't parse stays open with the
    /// problem shown.
    pub(super) fn edit_draft(&mut self, tui: &mut DefaultTerminal) -> Result<()> {
        terminal::stop_listening();
        ratatui::restore();
        let edited = self.run_editor();
        self.keep_draft();
        *tui = ratatui::init();
        terminal::listen(self.settings.mouse);
        tui.clear()?;
        self.reader.pictures.send_again();
        if let Err(error) = edited {
            self.error(format!("{error:#}"));
        }
        Ok(())
    }

    /// Writes the draft to a file, runs the editor on it, and reads it back.
    fn run_editor(&mut self) -> Result<()> {
        let Some(composer) = self.drafting.composer.as_mut() else {
            return Ok(());
        };
        let file = tempfile::Builder::new()
            .prefix("nitidus-")
            .suffix(".eml")
            .tempfile()
            .context("create the draft file")?;
        let text = self
            .drafting
            .unparsed
            .take()
            .unwrap_or_else(|| composer.draft.to_file());
        std::fs::write(file.path(), &text).context("write the draft file")?;
        let opened = Instant::now();
        system::edit(file.path())?;
        let edited = std::fs::read_to_string(file.path()).context("read the draft file")?;
        if edited == text && opened.elapsed() < EDITED_BY_HAND {
            bail!("The editor returned at once; if it opened a window, make it wait (code --wait)");
        }
        let parsed = composer.draft.update_from_file(&edited);
        if parsed.is_err() {
            self.drafting.unparsed = Some(edited);
        }
        parsed.context("the draft has a problem (e to edit again)")
    }

    /// Sends the draft, unless it has a problem.
    fn send_draft(&mut self) {
        self.send_or_ask(None);
    }

    /// Sends the draft at `when`, unless it has a problem.
    pub(super) fn send_draft_at(&mut self, when: Timestamp) {
        self.send_or_ask(Some(when));
    }

    /// Sends the draft at `when` or now, asking first when it seems to lack an attachment.
    fn send_or_ask(&mut self, when: Option<Timestamp>) {
        let composer = self.drafting.composer();
        if composer.is_some_and(|composer| composer.draft.forgets_attachment()) {
            let question = "It speaks of an attachment but has none. Send anyway?";
            let confirm = Confirm::new(question);
            self.overlay = Some(Overlay::Confirm(confirm, ConfirmFor::Unattached(when)));
        } else {
            self.send_checked(when);
        }
    }

    /// Sends the draft at `when` or now.
    pub(super) fn send_checked(&mut self, when: Option<Timestamp>) {
        let Some(draft) = self.take_ready_draft() else {
            return;
        };
        match when {
            Some(when) => self.send_later(draft, when),
            None => self.send_soon(draft),
        }
        self.keep_draft();
    }

    /// Closes the draft to send it, or says what stops it from being sent.
    fn take_ready_draft(&mut self) -> Option<Box<Draft>> {
        let composer = self.drafting.composer()?;
        if self.drafting.unparsed.is_some() {
            self.error("Fix the draft first (e to edit)");
            return None;
        }
        if let Some(problem) = composer.draft.problem() {
            self.error(format!("Can't send: {problem}"));
            return None;
        }
        let composer = self.drafting.composer.take()?;
        Some(Box::new(composer.draft))
    }

    /// Saves the draft to the drafts mailbox.
    fn save_draft(&mut self) {
        if self.drafting.unparsed.is_some() {
            self.error("Fix the draft first (e to edit)");
            return;
        }
        let Some(composer) = self.drafting.composer.take() else {
            return;
        };
        let errand = Errand::Save(Box::new(composer.draft));
        self.send_now(errand, "It goes to Drafts once there is a connection");
        self.keep_draft();
    }

    /// A draft went out or was saved: mark a replied message answered, and say so.
    pub(super) fn submitted(
        &mut self,
        settles: Option<&Awaiting>,
        submit: Submit,
        receipt: &Receipt,
    ) {
        if let Some(&Awaiting::Errand(id)) = settles {
            let sent = self.errand_done(id, receipt);
            if let Some(source) = sent.as_ref().and_then(|draft| replied(&draft.kind)) {
                self.answered(source);
            }
        }
        let said = match (submit, receipt.queued) {
            (Submit::Send, false) => "Message sent",
            (Submit::Send, true) => "Queued to send on the next sync",
            (Submit::SaveDraft, false) => "Saved to Drafts",
            (Submit::SaveDraft, true) => "Draft queued for the next sync",
        };
        self.report(said.to_owned(), receipt);
        for role in [Role::Drafts, Role::Sent] {
            if let Some(mailbox) = self.sidebar.find(role).map(|mailbox| mailbox.id.clone()) {
                self.check_mailbox(mailbox);
            }
        }
    }

    /// Shows a message as answered. The backend flagged it when the reply went out.
    pub(super) fn answered(&mut self, source: &MessageRef) {
        let ids = vec![source.id.clone()];
        let change = Change::Flag(Keyword::Answered, FlagChange::Add);
        let effect = self.boxes.change(source.mailbox.clone(), ids, change);
        self.boxes.confirm(effect, self.latest, &Receipt::default());
        self.show_list();
    }

    /// Asks for a file to attach.
    fn prompt_attachment(&mut self) {
        let prompt = Prompt::new("Attach file", "", "A path; ~ is your home");
        self.overlay = Some(Overlay::Prompt(prompt, PromptFor::Attach));
    }

    /// Attaches the file at `path` to the draft.
    pub(super) fn attach(&mut self, path: &str) {
        let file = system::expand_home(path);
        match self.drafting.composer.as_mut() {
            _ if !file.is_file() => self.error(format!("Not a file: {path}")),
            Some(composer) => {
                composer.draft.attach.push(file);
                self.keep_draft();
            }
            None => {}
        }
    }

    /// Asks which attachment to take off. Those a forward brings along stay with it.
    fn pick_detached(&mut self) {
        let attached = self.drafting.composer().map(|c| c.draft.attach.clone());
        let items: Vec<(String, PathBuf)> = attached
            .unwrap_or_default()
            .into_iter()
            .map(|path| (path.display().to_string(), path))
            .collect();
        if items.is_empty() {
            self.info("Nothing attached here to take off");
        } else {
            let picker = Picker::new("Take off which attachment?", items);
            self.overlay = Some(Overlay::Detach(picker));
        }
    }

    /// A key for the picker of attachments to take off.
    pub(super) fn on_detach_key(&mut self, mut picker: Picker<PathBuf>, key: KeyEvent) {
        match picker.handle(key) {
            Outcome::Open => self.overlay = Some(Overlay::Detach(picker)),
            Outcome::Cancelled => {}
            Outcome::Done(path) => {
                if let Some(draft) = self.drafting.draft_mut() {
                    draft.detach(&path);
                }
                self.keep_draft();
            }
        }
    }

    /// Asks before throwing the draft away.
    fn confirm_discard(&mut self) {
        self.overlay = Some(Overlay::Confirm(
            Confirm::new("Discard this message?"),
            ConfirmFor::Discard,
        ));
    }

    /// Throws the draft away.
    pub(super) fn discard_draft(&mut self) {
        self.drafting = Drafting::default();
        self.keep_draft();
        self.info("Discarded");
    }
}

/// The message a reply answers.
pub(super) fn replied(kind: &ComposeKind) -> Option<&MessageRef> {
    match kind {
        ComposeKind::Reply { source, .. } => Some(source),
        ComposeKind::New | ComposeKind::Forward(_) | ComposeKind::Draft(_) => None,
    }
}

#[cfg(test)]
mod tests {
    use ratatui::crossterm::event::KeyCode;

    use super::super::tests::{app, press, settings, settle, spec};
    use super::*;

    /// Opens a new message to Ada with `body`.
    fn write_to_ada(app: &mut App, body: &str) {
        press(app, "cada@x.test");
        app.on_key(KeyEvent::from(KeyCode::Enter));
        if let Some(draft) = app.drafting.draft_mut() {
            body.clone_into(&mut draft.body);
        }
    }

    #[test]
    fn a_draft_open_when_a_run_ends_is_open_in_the_next() {
        let (dir, mut app) = app();
        write_to_ada(&mut app, "Half written");
        app.keep_draft();
        drop(app);

        let config = dir.path().join("config.toml");
        let mut again = App::new(&spec(config), settings(), None);
        settle(&mut again);

        let draft = &again.drafting.composer().expect("the draft").draft;
        assert_eq!(draft.body, "Half written");
    }

    #[test]
    fn a_missing_attachment_is_asked_about_before_sending() {
        let (_dir, mut app) = app();
        write_to_ada(&mut app, "The plan is attached.");

        press(&mut app, "s");
        let held = app.drafting.is_open();
        press(&mut app, "y");

        assert!(held && !app.drafting.is_open());
    }

    #[test]
    fn a_new_message_shows_the_signature_it_will_carry() {
        let (_dir, mut app) = app();

        press(&mut app, "c");

        let draft = &app.drafting.composer().expect("a draft").draft;
        assert_eq!(draft.body, "\n\n-- \nRae\n");
    }

    #[test]
    fn only_a_reply_marks_its_source_answered() {
        let source = MessageRef {
            mailbox: "INBOX".into(),
            id: "1".into(),
        };
        let reply = ComposeKind::Reply {
            source: source.clone(),
            scope: ReplyScope::All,
        };

        assert_eq!(
            (replied(&reply), replied(&ComposeKind::Forward(source))),
            (
                Some(&MessageRef {
                    mailbox: "INBOX".into(),
                    id: "1".into()
                }),
                None
            )
        );
    }
}
