//! Starting drafts, and sending or saving them.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, anyhow, bail};
use himalaya::account::context::Account;
use jiff::Timestamp;

use super::{Format, MailClient};
use crate::mail::draft::{ANSWER_FILE, Thread, template_argv};
use crate::mail::envelope::Address;
use crate::mail::{
    ComposeKind, Draft, FlagChange, Keyword, Message, MessageRef, Receipt, Selection, Submit,
    Template,
};
use crate::system;

impl MailClient {
    /// The template a draft of `kind` starts from. `kept` is the message it answers, when it has
    /// been read before.
    pub fn template(&mut self, kind: &ComposeKind, kept: Option<&Message>) -> Result<Template> {
        if let ComposeKind::Draft(saved) = kind {
            return self.saved_draft(saved);
        }
        let argv = template_argv(kind).context("no template command")?;
        let mut template: Template = self.run(argv.iter().map(String::as_str))?.decode()?;
        let account = self.session.email.as_ref().map(|(account, _)| account);
        template.body.push_str(&account.map_or_default(signature));
        template.thread = match kept {
            Some(message) => thread(kind, message),
            None => self.read_thread(kind)?,
        };
        Ok(template)
    }

    /// The template a draft of `kind` starts from, made of what is kept, without connecting.
    pub fn offline_template(&self, kind: &ComposeKind, kept: Option<&Message>) -> Result<Template> {
        let account = self.configured_account()?;
        let email = account.email.clone();
        let sender = email.map(|email| Address {
            name: account.display_name.clone(),
            email,
        });
        let mut template = match (kind, kept) {
            (ComposeKind::New, _) => Template::blank(sender),
            (ComposeKind::Reply { scope, .. }, Some(source)) => {
                Template::reply(source, *scope, sender)
            }
            (ComposeKind::Forward(_), Some(source)) => Template::forward(source, sender),
            (ComposeKind::Draft(_), _) => bail!("Opening a saved draft needs a connection"),
            (ComposeKind::Reply { .. } | ComposeKind::Forward(_), None) => {
                bail!("This message hasn't been read yet, so answering it needs a connection")
            }
        };
        template.body.push_str(&signature(&account));
        template.thread = kept.and_then(|source| thread(kind, source));
        Ok(template)
    }

    /// The account as it is written.
    fn configured_account(&self) -> Result<Account> {
        let (shared, _, own) = self.accounts.resolve(self.session.account.name)?;
        Ok(Account::from(shared).merge(Account::from(own)))
    }

    /// The thread a draft of `kind` joins, read from the message it answers.
    fn read_thread(&mut self, kind: &ComposeKind) -> Result<Option<Thread>> {
        let Some(source) = kind.source() else {
            return Ok(None);
        };
        let message = self.read_message(source)?;
        Ok(thread(kind, &message))
    }

    /// The template a saved draft makes, its attachments written out to go with it again.
    fn saved_draft(&mut self, saved: &MessageRef) -> Result<Template> {
        let message = self.read_message(saved)?;
        let raw = self.read_source(saved)?;
        let files = if message.attachments().next().is_some() {
            let dir = system::scratch_dir(&format!("draft-{}", saved.id))?;
            self.download_attachments(saved, None, &dir)?
        } else {
            Vec::new()
        };
        let files = files.into_iter().map(PathBuf::from).collect();
        Ok(Template::from_saved(&message, &raw, files))
    }

    /// Sends the draft or saves it to the drafts mailbox; a reopened draft is then deleted, as
    /// what was sent or saved replaces it.
    pub fn submit(&mut self, draft: &Draft, submit: Submit) -> Result<Receipt> {
        let body = temporary(draft.body.as_bytes())?;
        let receipt = match (&draft.kind, &draft.thread) {
            _ if draft.rsvp.is_some() => self.submit_answer(draft, body.path(), submit),
            (ComposeKind::Reply { .. } | ComposeKind::Draft(_), Some(thread)) => {
                self.submit_threaded(draft, thread, body.path(), submit)
            }
            (ComposeKind::Forward(source), Some(thread)) => {
                let draft = self.forward_from_where_it_is(draft, source, thread)?;
                self.submit_directly(&draft, body.path(), submit)
            }
            (_, _) => self.submit_directly(draft, body.path(), submit),
        }?;
        self.after_submit(draft, submit);
        Ok(receipt)
    }

    /// The message [`Self::submit`] would send, built the same way but sent nowhere.
    pub(super) fn build(&mut self, draft: &Draft) -> Result<Vec<u8>> {
        let body = temporary(draft.body.as_bytes())?;
        match (&draft.kind, &draft.thread) {
            _ if draft.rsvp.is_some() => self.build_answer(draft, body.path()),
            (ComposeKind::Reply { .. } | ComposeKind::Draft(_), Some(thread)) => {
                self.build_threaded(draft, thread, body.path())
            }
            (ComposeKind::Forward(source), Some(thread)) => {
                let draft = self.forward_from_where_it_is(draft, source, thread)?;
                self.print(&draft.print_argv(utf8(body.path())?))
            }
            (_, _) => self.print(&draft.print_argv(utf8(body.path())?)),
        }
    }

    /// Runs a command that prints a message it built.
    fn print(&mut self, argv: &[String]) -> Result<Vec<u8>> {
        let built = self.run_into(Format::Raw, argv.iter().map(String::as_str))?;
        built.bytes.context("himalaya built no message")
    }

    /// The forward `draft` of `source`, found where that is now.
    fn forward_from_where_it_is(
        &mut self,
        draft: &Draft,
        source: &MessageRef,
        thread: &Thread,
    ) -> Result<Draft> {
        let source = self.locate(source, thread)?;
        let source = source.context("the message to forward is gone")?;
        Ok(Draft {
            kind: ComposeKind::Forward(source),
            ..draft.clone()
        })
    }

    /// Submits a draft through the one command that builds it.
    fn submit_directly(&mut self, draft: &Draft, body: &Path, submit: Submit) -> Result<Receipt> {
        let argv = draft.submit_argv(utf8(body)?, submit);
        self.run(argv.iter().map(String::as_str))?.decode()
    }

    /// Submits a draft that belongs to `thread`: Himalaya builds the message, the thread's headers
    /// are added, and the result goes out as it is. `message compose` has no flag for them, and
    /// `message reply` would need the message answered to still be where it was.
    fn submit_threaded(
        &mut self,
        draft: &Draft,
        thread: &Thread,
        body: &Path,
        submit: Submit,
    ) -> Result<Receipt> {
        let built = self.build_threaded(draft, thread, body)?;
        self.submit_built(&built, submit)
    }

    /// Builds what [`Self::submit_threaded`] submits.
    fn build_threaded(&mut self, draft: &Draft, thread: &Thread, body: &Path) -> Result<Vec<u8>> {
        let built = self.print(&draft.build_argv(utf8(body)?))?;
        Ok(thread.head(&built))
    }

    /// Submits the answer to an invitation: a message with the answer as a calendar part, which is
    /// what the organizer's calendar reads.
    fn submit_answer(&mut self, draft: &Draft, body: &Path, submit: Submit) -> Result<Receipt> {
        let built = self.build_answer(draft, body)?;
        self.submit_built(&built, submit)
    }

    /// Builds what [`Self::submit_answer`] submits.
    fn build_answer(&mut self, draft: &Draft, body: &Path) -> Result<Vec<u8>> {
        let rsvp = draft.rsvp.as_ref().context("no answer to give")?;
        let own = self.configured_account()?.email;
        let calendar = rsvp.calendar(own.as_deref(), Timestamp::now())?;
        let dir = tempfile::tempdir().context("create a temporary directory")?;
        let file = dir.path().join(ANSWER_FILE);
        std::fs::write(&file, calendar).context("write the answer")?;
        let mut draft = draft.clone();
        draft.attach.push(file);
        let built = self.print(&draft.build_argv(utf8(body)?))?;
        let labeled = labeled_reply(&built)?;
        let thread = draft.thread.unwrap_or_default();
        Ok(thread.head(&labeled))
    }

    /// Sends or saves `message` as it is.
    fn submit_built(&mut self, message: &[u8], submit: Submit) -> Result<Receipt> {
        let message = temporary(message)?;
        let path = utf8(message.path())?;
        match submit {
            Submit::Send => self.run(["message", "send", "--", path]),
            Submit::SaveDraft => {
                self.run(["message", "add", "-m", "drafts", "-f", "seen", "--", path])
            }
        }?
        .decode()
    }

    /// Tidies up behind a draft that was sent or saved: deletes the saved one it replaces, and
    /// flags the message it answers. The draft is safely away, so a failure here is not one of
    /// sending.
    pub(super) fn after_submit(&mut self, draft: &Draft, submit: Submit) {
        if let ComposeKind::Draft(saved) = &draft.kind {
            let _ignored = self.delete_messages(&only(saved));
        }
        if let (ComposeKind::Reply { source, .. }, Submit::Send, Some(thread)) =
            (&draft.kind, submit, &draft.thread)
            && let Ok(Some(source)) = self.locate(source, thread)
        {
            let _ignored = self.set_flag(&only(&source), Keyword::Answered, FlagChange::Add);
        }
    }

    /// Where the message a draft answers is now: where it was, or wherever it has been moved.
    fn locate(&mut self, source: &MessageRef, thread: &Thread) -> Result<Option<MessageRef>> {
        let Some(message_id) = thread.source() else {
            return Ok(Some(source.clone()));
        };
        let wanted = [message_id.to_owned()];
        let once = [source.id.clone()];
        if let Some(found) = self.find_in(&source.mailbox, &wanted, &once)? {
            return Ok(Some(found));
        }
        for mailbox in self.list_mailboxes()? {
            if let Some(found) = self.find_in(&mailbox.id, &wanted, &once)? {
                return Ok(Some(found));
            }
        }
        Ok(None)
    }

    /// The message of `mailbox` with the `Message-ID` in `wanted`, and once with the id in `once`.
    fn find_in(
        &mut self,
        mailbox: &str,
        wanted: &[String],
        once: &[String],
    ) -> Result<Option<MessageRef>> {
        let found = self
            .find_messages(mailbox, wanted, once)?
            .into_iter()
            .next();
        Ok(found.map(|id| MessageRef {
            mailbox: mailbox.to_owned(),
            id,
        }))
    }
}

/// The thread a draft of `kind` joins when it answers `source`.
fn thread(kind: &ComposeKind, source: &Message) -> Option<Thread> {
    match kind {
        ComposeKind::Reply { .. } => Thread::answering(&source.headers),
        ComposeKind::Forward(_) => Thread::forwarding(&source.headers),
        ComposeKind::New | ComposeKind::Draft(_) => None,
    }
}

/// `built` with its last calendar part labeled a reply. `--attach` takes the media type from the
/// file name and has no way to give the `method`, without which calendars ignore the part.
fn labeled_reply(built: &[u8]) -> Result<Vec<u8>> {
    let label = b"Content-Type: text/calendar";
    let mut windows = built.windows(label.len());
    let at = windows
        .rposition(|window| window == label)
        .context("himalaya built no calendar part")?;
    let (before, after) = built.split_at(at + label.len());
    Ok([before, b"; method=REPLY; charset=utf-8", after].concat())
}

/// The account's signature under its separator, empty without one. No command prints it, so the
/// account is read from Himalaya's own types.
fn signature(account: &Account) -> String {
    let signature = account.resolve_signature(None, None).map(str::trim_end);
    signature.map_or_default(|signature| format!("\n\n{}{signature}\n", account.signature_delim()))
}

/// A selection of one message.
fn only(message: &MessageRef) -> Selection {
    Selection {
        mailbox: message.mailbox.clone(),
        ids: vec![message.id.clone()],
    }
}

/// `content` in a file that is deleted when dropped.
pub(super) fn temporary(content: &[u8]) -> Result<tempfile::NamedTempFile> {
    let file = tempfile::NamedTempFile::new().context("create a temporary file")?;
    std::fs::write(file.path(), content).context("write a temporary file")?;
    Ok(file)
}

/// `path` as an argv holds it.
pub(super) fn utf8(path: &Path) -> Result<&str> {
    path.to_str()
        .ok_or_else(|| anyhow!("the temporary path is not UTF-8"))
}
