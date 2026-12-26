//! Writing mail: what a draft answers, the template it starts from, and how it is submitted.
//!
//! Himalaya builds every message. A draft starts from its JSON template, round-trips through the
//! user's editor as a plain file ([`mod@file`]), and goes back through the same command's flags
//! ([`argv`]).

mod argv;
mod file;
mod kept;
mod saved;
mod thread;

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

pub use self::argv::template_argv;
pub use self::file::split_addresses;
pub use self::thread::Thread;
use super::envelope::Address;
use super::selection::MessageRef;
use super::{Answer, Invitation, Message, Rsvp};

/// The file name an answer to an invitation is attached under.
pub const ANSWER_FILE: &str = "invite.ics";

/// Words that speak of an attachment.
const ATTACHED: [&str; 5] = [
    "attached",
    "attachment",
    "attachments",
    "attaching",
    "enclosed",
];

/// What a draft answers, which decides the command that builds and sends it.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub enum ComposeKind {
    /// A new message.
    New,

    /// A reply to `source`.
    Reply {
        /// The message replied to.
        source: MessageRef,

        /// Who the reply goes to.
        scope: ReplyScope,
    },

    /// A forward of a message, carrying its attachments.
    Forward(MessageRef),

    /// A saved draft, opened again; what is sent or saved replaces it.
    Draft(MessageRef),
}

impl ComposeKind {
    /// The message a reply or forward is built from.
    pub fn source(&self) -> Option<&MessageRef> {
        match self {
            Self::Reply { source, .. } | Self::Forward(source) => Some(source),
            Self::New | Self::Draft(_) => None,
        }
    }
}

/// Who a reply goes to.
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub enum ReplyScope {
    /// The sender alone.
    Sender,

    /// The sender and every other recipient.
    All,
}

/// Whether a draft goes out or into the drafts mailbox.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Submit {
    /// Send it, keeping a copy where the account says.
    Send,

    /// Save it to the drafts mailbox.
    SaveDraft,
}

/// The template `message compose|reply|forward` prints under `--json`.
#[derive(Clone, Debug, Default, Deserialize)]
pub struct Template {
    /// The sender, from the account.
    from: Option<Address>,

    /// The primary recipients.
    #[serde(default)]
    to: Vec<Address>,

    /// The carbon-copy recipients.
    #[serde(default)]
    cc: Vec<Address>,

    /// The blind carbon-copy recipients.
    #[serde(default)]
    bcc: Vec<Address>,

    /// The subject, `Re:` or `Fwd:` already added.
    pub subject: Option<String>,

    /// The body, the quote already laid out.
    #[serde(default)]
    pub body: String,

    /// The attachments the source brings along, named only.
    #[serde(default)]
    attachments: Vec<TemplateAttachment>,

    /// Files to attach: those of a saved draft, written out again.
    #[serde(skip)]
    pub files: Vec<PathBuf>,

    /// The conversation it belongs to.
    #[serde(skip)]
    pub thread: Option<Thread>,
}

/// An attachment a template names.
#[derive(Clone, Debug, Deserialize)]
struct TemplateAttachment {
    /// The file name, `None` when the part names none.
    filename: Option<String>,
}

/// A message being written: the template as the user edited it.
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Draft {
    /// What the draft answers.
    pub kind: ComposeKind,

    /// The sender, `None` for the account's address.
    pub from: Option<String>,

    /// The primary recipients, one address each.
    pub to: Vec<String>,

    /// The carbon-copy recipients.
    pub cc: Vec<String>,

    /// The blind carbon-copy recipients.
    pub bcc: Vec<String>,

    /// The subject.
    pub subject: String,

    /// The body, quote included, as it will be sent.
    pub body: String,

    /// Files to attach.
    pub attach: Vec<PathBuf>,

    /// Attachments the source brings along (a forward), named only.
    pub carried: Vec<String>,

    /// The conversation it belongs to, `None` when it starts one.
    #[serde(default)]
    pub thread: Option<Thread>,

    /// The answer to an invitation it carries.
    #[serde(default)]
    pub rsvp: Option<Rsvp>,
}

impl Draft {
    /// A draft of `kind`, filled from its template.
    pub fn from_template(kind: ComposeKind, template: Template) -> Self {
        let addresses = |list: &[Address]| list.iter().map(Address::written).collect();
        let carried = template
            .attachments
            .into_iter()
            .filter_map(|a| a.filename)
            .collect();
        Self {
            kind,
            from: template.from.as_ref().map(Address::written),
            to: addresses(&template.to),
            cc: addresses(&template.cc),
            bcc: addresses(&template.bcc),
            subject: template.subject.unwrap_or_default(),
            body: template.body,
            attach: template.files,
            carried,
            thread: template.thread,
            rsvp: None,
        }
    }

    /// The message giving `answer` to the invitation in `message`, which is `source`; `None` when
    /// it holds none that can be answered.
    pub fn answering(message: &Message, source: MessageRef, answer: Answer) -> Option<Self> {
        let event = message.invitation().filter(Invitation::can_be_answered)?;
        let host = event.organizer?;
        let scope = ReplyScope::Sender;
        let kind = ComposeKind::Reply { source, scope };
        let template = Template {
            to: vec![host],
            subject: Some(format!("{}: {}", answer.said(), event.title)),
            body: format!("{}: {}\n", answer.said(), event.title),
            thread: Thread::answering(&message.headers),
            ..Template::default()
        };
        let sent_to = message.headers.to.iter().chain(&message.headers.cc);
        let rsvp = Rsvp {
            invitation: message.calendar.clone()?,
            answer,
            sent_to: sent_to.map(|address| address.email.clone()).collect(),
        };
        Some(Self {
            rsvp: Some(rsvp),
            ..Self::from_template(kind, template)
        })
    }

    /// Puts `words` before the signature and quote the draft starts with.
    pub fn begin_with(&mut self, words: &str) {
        self.body = format!("{words}\n\n{}", self.body.trim_start_matches('\n'));
    }

    /// What stops the draft from being sent, if anything.
    pub fn problem(&self) -> Option<String> {
        let mut recipients = self.to.iter().chain(&self.cc).chain(&self.bcc).peekable();
        if recipients.peek().is_none() {
            return Some("no recipients".to_owned());
        }
        let lost = recipients.find(|address| !address.contains('@'))?;
        Some(format!("“{lost}” is not an address"))
    }

    /// Whether the text speaks of an attachment and there is none. What it quotes doesn't count.
    pub fn forgets_attachment(&self) -> bool {
        let own = self.body.lines().filter(|line| !line.starts_with('>'));
        let speaks = own
            .take_while(|line| *line != "-- ")
            .flat_map(|line| line.split(|c: char| !c.is_alphabetic()))
            .any(|word| ATTACHED.contains(&word.to_lowercase().as_str()));
        speaks && self.attachment_names().next().is_none()
    }

    /// Takes the attachment `path` off again.
    pub fn detach(&mut self, path: &Path) {
        self.attach.retain(|attached| attached != path);
    }

    /// Every attachment's file name: those carried from the source, those added, then the answer to
    /// an invitation.
    pub fn attachment_names(&self) -> impl Iterator<Item = String> + '_ {
        let added = self.attach.iter().map(|path| {
            path.file_name()
                .map_or_default(|name| name.to_string_lossy().into_owned())
        });
        let answer = self.rsvp.iter().map(|_| ANSWER_FILE.to_owned());
        self.carried.iter().cloned().chain(added).chain(answer)
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use rstest::rstest;

    use super::*;

    fn draft() -> Draft {
        Draft::from_template(ComposeKind::New, Template::default())
    }

    #[rstest]
    #[case::to(&["a@x.test"], &[], None)]
    #[case::bcc_alone(&[], &["b@x.test"], None)]
    #[case::nobody(&[], &[], Some("no recipients"))]
    #[case::a_bare_name(&["ada"], &[], Some("“ada” is not an address"))]
    fn a_draft_needs_someone_to_send_to(
        #[case] to: &[&str],
        #[case] bcc: &[&str],
        #[case] problem: Option<&str>,
    ) {
        let mut draft = draft();
        draft.to = to.iter().map(|&a| a.to_owned()).collect();
        draft.bcc = bcc.iter().map(|&a| a.to_owned()).collect();

        assert_eq!(draft.problem().as_deref(), problem);
    }

    #[rstest]
    #[case::spoken_of("The plan is attached.", &[], true)]
    #[case::and_there("The plan is attached.", &["/tmp/plan.pdf"], false)]
    #[case::only_quoted("Thanks!\n> See the attachment", &[], false)]
    #[case::only_in_the_signature("Hi\n-- \nNo attachments please", &[], false)]
    #[case::not_spoken_of("I'm quite attaché", &[], false)]
    fn a_forgotten_attachment_is_noticed(
        #[case] body: &str,
        #[case] attach: &[&str],
        #[case] forgotten: bool,
    ) {
        let mut draft = draft();
        body.clone_into(&mut draft.body);
        draft.attach = attach.iter().map(PathBuf::from).collect();

        assert_eq!(draft.forgets_attachment(), forgotten);
    }

    #[test]
    fn attachments_list_the_carried_ones_then_the_added() {
        let mut draft = draft();
        draft.carried = vec!["engine.pdf".into()];
        draft.attach = vec![PathBuf::from("/tmp/notes.txt")];

        assert_eq!(
            draft.attachment_names().collect::<Vec<_>>(),
            ["engine.pdf", "notes.txt"]
        );
    }

    #[test]
    fn a_template_fills_the_draft_with_addresses_written_out() {
        let json = serde_json::json!({
            "from": { "name": "Rae", "email": "rae@x.test" },
            "to": [{ "name": "Ada", "email": "ada@x.test" }],
            "subject": "Re: Hi",
            "body": "> hi\n",
            "attachments": [{ "filename": "a.pdf" }, { "filename": null }],
        });
        let template: Template = serde_json::from_value(json).expect("a template");

        let draft = Draft::from_template(ComposeKind::New, template);

        assert_eq!(
            (
                draft.from.as_deref(),
                draft.to,
                draft.subject,
                draft.carried
            ),
            (
                Some("Rae <rae@x.test>"),
                vec!["Ada <ada@x.test>".to_owned()],
                "Re: Hi".to_owned(),
                vec!["a.pdf".to_owned()]
            )
        );
    }
}
