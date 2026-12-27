//! What the app asks the worker to do, and the job that answers each request.

use std::path::PathBuf;

use anyhow::{Result, bail};
use jiff::Timestamp;

use super::leftovers::clear;
use super::pictures::{self, Wanted};
use super::response::{Response, Write};
use super::{AccountSpec, Lane, Reach};
use crate::mail::{
    ComposeKind, Draft, FlagUpdate, HeldMail, Labeling, MailClient, MaskedAddress, MaskedState,
    Message, MessageRef, PageQuery, Receipt, Selection, Submit, Transfer,
};
use crate::store::Errand;

/// A request to the worker.
pub enum Request {
    /// List the configured accounts.
    Accounts,

    /// List the account's mailboxes.
    Mailboxes,

    /// One page of a listing or search.
    Envelopes(Listing),

    /// How many unread messages each mailbox has.
    Counts,

    /// Read a message the user selected.
    Read(MessageRef),

    /// Read a message the user may select next.
    Fetch(MessageRef),

    /// Read a message's raw source.
    Source(MessageRef),

    /// Read images that came with a message.
    Pictures(MessageRef, Vec<Wanted>),

    /// Ask web servers for images a message only points to.
    RemotePictures(MessageRef, Vec<Wanted>),

    /// Set or clear a keyword.
    Flag(FlagUpdate),

    /// Move messages to another mailbox.
    Move(Transfer),

    /// Copy messages to another mailbox.
    Copy(Transfer),

    /// Move messages to the trash, or delete them there.
    Delete(Selection),

    /// Move messages back to where they came from.
    BringBack(BringBack),

    /// Do what a run that ended early left undone.
    Finish(Box<Errand>),

    /// Which mailboxes these messages are in.
    Labels(Vec<String>),

    /// Put a label on messages or take it off.
    Label(Labeling),

    /// Create a mailbox by name.
    CreateMailbox(String),

    /// Rename a mailbox.
    RenameMailbox(MailboxRename),

    /// Delete a mailbox by id.
    DeleteMailbox(String),

    /// Fetch the template a draft starts from.
    Template(Box<Opening>),

    /// Send or save a draft.
    Submit(Box<Draft>, Submit),

    /// The account's address book.
    Contacts,

    /// Whether the account has masked addresses.
    Masks,

    /// The account's masked addresses.
    MaskedAddresses,

    /// Make a masked address for what this says.
    MakeMasked(String),

    /// Have mail to a masked address arrive, or not.
    SetMasked(MaskedAddress, MaskedState),

    /// Have the server send a draft at a time.
    Hold(Box<Draft>, Timestamp),

    /// Which messages the server holds until their time.
    HeldMail,

    /// Take a message back from the server that holds it, into Drafts.
    Release(HeldMail),

    /// Write a message's attachments to a directory.
    Download(Download),

    /// Finish what is due in every account but the one open.
    ClearOthers(AccountSpec),
}

/// A draft to start.
#[derive(Clone, Debug)]
pub struct Opening {
    /// What it answers.
    pub kind: ComposeKind,

    /// The message it answers, when it has been read before.
    pub source: Option<Message>,

    /// Whether to start it from the local copy without trying the backend.
    pub offline: bool,
}

/// A page to list, and why.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Listing {
    /// The page.
    pub query: PageQuery,

    /// What the app does with it.
    pub purpose: ListingPurpose,
}

/// What the app does with a listed page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ListingPurpose {
    /// Show a mailbox never listed before.
    Open,

    /// Bring the copy of a mailbox up to date.
    Check,

    /// List a whole mailbox, page by page.
    Pass,

    /// See what is newest in a mailbox nobody has opened, to fetch it ahead.
    Stock,

    /// Show what a search found.
    Search,

    /// Show what a search of every mailbox found in one of them.
    Scan,
}

impl ListingPurpose {
    /// The lane a listing for this purpose runs on.
    fn lane(self) -> Lane {
        match self {
            Self::Open | Self::Search => Lane::Read,
            Self::Check | Self::Pass | Self::Stock | Self::Scan => Lane::Background,
        }
    }
}

/// Messages moved back, found by `Message-ID` because the move may have renumbered them.
#[derive(Clone, Debug)]
pub struct BringBack {
    /// The mailbox they went to, with the ids they had before, and the one they go back to.
    pub transfer: Transfer,

    /// Their `Message-ID`s.
    pub message_ids: Vec<String>,
}

/// A mailbox renamed.
pub struct MailboxRename {
    /// The mailbox's id.
    pub mailbox: String,

    /// Its new name.
    pub name: String,
}

/// Attachments written to a directory, and what follows.
pub struct Download {
    /// The message carrying them.
    pub message: MessageRef,

    /// The id of the only one wanted, all of them when `None`.
    pub only: Option<String>,

    /// Where they go.
    pub dir: PathBuf,

    /// What the app does with them once written.
    pub then: AfterDownload,
}

/// What the app does with downloaded attachments.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AfterDownload {
    /// Open them with the system's opener.
    Open,

    /// Say where they were saved.
    Report,
}

impl Request {
    /// The lane this request runs on.
    #[expect(clippy::too_many_lines, reason = "one line per request")]
    pub fn lane(&self) -> Lane {
        match self {
            Self::Envelopes(listing) => listing.purpose.lane(),
            Self::Accounts
            | Self::Mailboxes
            | Self::Read(_)
            | Self::Source(_)
            | Self::Pictures(..)
            | Self::Labels(_)
            | Self::Masks
            | Self::MaskedAddresses
            | Self::HeldMail
            | Self::Template(_)
            | Self::Download(_) => Lane::Read,
            Self::Contacts | Self::Counts | Self::Fetch(_) | Self::ClearOthers(_) => {
                Lane::Background
            }
            Self::RemotePictures(..) => Lane::Web,
            Self::Flag(_)
            | Self::Move(_)
            | Self::Copy(_)
            | Self::Label(_)
            | Self::Delete(_)
            | Self::BringBack(_)
            | Self::Finish(_)
            | Self::CreateMailbox(_)
            | Self::RenameMailbox(_)
            | Self::DeleteMailbox(_)
            | Self::MakeMasked(_)
            | Self::SetMasked(..)
            | Self::Submit(..)
            | Self::Hold(..)
            | Self::Release(_) => Lane::Write,
        }
    }

    /// Whether it changes messages where they are kept. Sending adds one, and may wait on a server.
    pub fn rewrites(&self) -> bool {
        self.lane() == Lane::Write && !matches!(self, Self::Submit(..) | Self::Hold(..))
    }

    /// Runs the request over the session and answers it.
    #[expect(clippy::too_many_lines, reason = "one line per request")]
    pub fn run(self, client: &mut MailClient) -> Response {
        match self {
            Self::Accounts => answer("list accounts", client.accounts(), Response::Accounts),
            Self::Mailboxes => mailboxes(client),
            Self::Counts => answer("count", client.count_mailboxes(), Response::Counts),
            Self::Envelopes(listing) => envelopes(client, &listing),
            Self::Read(message) | Self::Fetch(message) => read(client, &message),
            Self::Source(message) => source(client, message),
            Self::Pictures(message, wanted) => {
                let arrived = pictures::here(client, &message, wanted);
                answer("read images", arrived, |arrived| {
                    Response::Pictures(message, arrived)
                })
            }
            Self::RemotePictures(message, wanted) => {
                Response::RemotePictures(message, pictures::remote(&wanted))
            }
            Self::Flag(update) => flag(client, &update),
            Self::Move(transfer) => moved(client, &transfer),
            Self::Copy(transfer) => copied(client, &transfer),
            Self::Labels(ids) => answer("read labels", client.read_labels(&ids), Response::Labels),
            Self::Label(labeling) => answer("label", client.label(&labeling), |receipt| {
                Response::Wrote(Write::Flag, receipt)
            }),
            Self::Delete(selection) => delete(client, &selection),
            Self::BringBack(back) => bring_back(client, back),
            Self::Finish(errand) => {
                answer("finish", finish(client, *errand), |()| Response::Finished)
            }
            Self::CreateMailbox(name) => create_mailbox(client, &name),
            Self::RenameMailbox(rename) => rename_mailbox(client, &rename),
            Self::DeleteMailbox(id) => delete_mailbox(client, &id),
            Self::Template(opening) => template(client, *opening),
            Self::Submit(draft, how) => submit(client, &draft, how),
            Self::Contacts => answer("read contacts", client.contacts(), Response::Contacts),
            Self::Masks => {
                let has = client.has_masked_addresses();
                answer("ask for masked addresses", has, Response::Masks)
            }
            Self::MaskedAddresses => {
                let listed = client.masked_addresses();
                answer("list masked addresses", listed, Response::MaskedAddresses)
            }
            Self::MakeMasked(description) => {
                let made = client.make_masked_address(&description);
                answer("make an address", made, Response::MaskedMade)
            }
            Self::SetMasked(address, state) => {
                let set = client.set_masked_state(&address, state);
                answer("change the address", set, |()| {
                    Response::MaskedSet(address, state)
                })
            }
            Self::Hold(draft, at) => answer("send later", client.hold(&draft, at), Response::Held),
            Self::HeldMail => answer("list held mail", client.held_mail(), Response::HeldMail),
            Self::Release(mail) => answer("take back", client.release(&mail), Response::Released),
            Self::Download(job) => download(client, &job),
            Self::ClearOthers(spec) => clear_others(&spec),
        }
    }
}

/// What is due in the other accounts, done over sessions of their own.
fn clear_others(spec: &AccountSpec) -> Response {
    let cleared = clear(spec, spec.account.as_deref());
    answer("send from other accounts", cleared, Response::Cleared)
}

/// The response `respond` makes of `result`, or a failure naming `action`.
fn answer<T>(
    action: &'static str,
    result: Result<T>,
    respond: impl FnOnce(T) -> Response,
) -> Response {
    result.map_or_else(|error| Response::failed(action, &error), respond)
}

/// The mailboxes.
fn mailboxes(client: &mut MailClient) -> Response {
    answer(
        "list mailboxes",
        client.list_mailboxes(),
        Response::Mailboxes,
    )
}

/// One page.
fn envelopes(client: &mut MailClient, listing: &Listing) -> Response {
    let page = client.list_envelopes(&listing.query);
    answer("list envelopes", page, Response::Envelopes)
}

/// Messages moved back, answered with how many were found.
fn bring_back(client: &mut MailClient, back: BringBack) -> Response {
    let moved = move_found(client, &back.transfer, &back.message_ids);
    answer("undo", moved, |count| Response::BroughtBack(back, count))
}

/// Does `transfer` on the messages with these `Message-ID`s, which once had its ids, answering how
/// many there were.
fn move_found(
    client: &mut MailClient,
    transfer: &Transfer,
    message_ids: &[String],
) -> Result<usize> {
    let ids = client.find_messages(&transfer.from.mailbox, message_ids, &transfer.from.ids)?;
    let count = ids.len();
    if count > 0 {
        let mut found = transfer.clone();
        found.from.ids = ids;
        all_done(&client.move_messages(&found)?)?;
    }
    Ok(count)
}

/// Does what is left of an errand. Messages are found by `Message-ID`, so those already gone are
/// passed over; a draft is saved, because it may have been sent already.
#[expect(clippy::too_many_lines, reason = "one line per errand")]
pub fn finish(client: &mut MailClient, errand: Errand) -> Result<()> {
    match errand {
        Errand::Move {
            transfer,
            message_ids,
        } => move_found(client, &transfer, &message_ids).map(drop),
        Errand::Delete {
            selection,
            message_ids,
        } => on_found(client, selection, &message_ids, MailClient::delete_messages),
        Errand::Flag {
            update,
            message_ids,
        } => on_found(client, update.selection, &message_ids, |client, found| {
            client.set_flag(found, update.keyword, update.change)
        }),
        Errand::Copy {
            transfer,
            message_ids,
        } => message_ids
            .iter()
            .try_for_each(|message_id| copy_missing(client, &transfer, message_id)),
        Errand::Label(labeling) => all_done(&client.label(&labeling)?),
        // A draft saved twice is a nuisance; one never saved is lost.
        Errand::Send(draft) | Errand::Save(draft) => {
            all_done(&client.submit(&draft, Submit::SaveDraft)?)
        }
    }
}

/// Copies the message with `message_id`, unless where it goes has it already.
fn copy_missing(client: &mut MailClient, transfer: &Transfer, message_id: &String) -> Result<()> {
    let Transfer { from, to, .. } = transfer;
    let wanted = std::slice::from_ref(message_id);
    if !client.find_messages(to, wanted, &from.ids)?.is_empty() {
        return Ok(());
    }
    on_found(client, from.clone(), wanted, |client, found| {
        client.copy_messages(&Transfer {
            from: found.clone(),
            to: to.clone(),
            marks: Vec::new(),
        })
    })
}

/// Runs `command` on those of `selection` its mailbox still holds, by `Message-ID`.
fn on_found(
    client: &mut MailClient,
    selection: Selection,
    message_ids: &[String],
    command: impl FnOnce(&mut MailClient, &Selection) -> Result<Receipt>,
) -> Result<()> {
    let ids = client.find_messages(&selection.mailbox, message_ids, &selection.ids)?;
    if ids.is_empty() {
        return Ok(());
    }
    all_done(&command(client, &Selection { ids, ..selection })?)
}

/// An error naming the items `receipt` says failed, if any did.
fn all_done(receipt: &Receipt) -> Result<()> {
    match receipt.errors.as_slice() {
        [] => Ok(()),
        [first, ..] => bail!("{first}"),
    }
}

/// A message's source as text, answered with the message it belongs to.
fn source(client: &mut MailClient, message: MessageRef) -> Response {
    let raw = client.read_source(&message);
    answer("read source", raw, |raw| {
        let text = String::from_utf8_lossy(&raw).replace("\r\n", "\n");
        Response::Source(message, text)
    })
}

/// A keyword change.
fn flag(client: &mut MailClient, update: &FlagUpdate) -> Response {
    let receipt = client.set_flag(&update.selection, update.keyword, update.change);
    answer("update flag", receipt, |receipt| {
        Response::Wrote(Write::Flag, receipt)
    })
}

/// A move, described for the status bar.
fn moved(client: &mut MailClient, transfer: &Transfer) -> Response {
    let write = Write::Move {
        count: transfer.from.ids.len(),
        to: transfer.to.clone(),
    };
    answer("move", client.move_messages(transfer), |receipt| {
        Response::Wrote(write, receipt)
    })
}

/// A copy, described for the status bar.
fn copied(client: &mut MailClient, transfer: &Transfer) -> Response {
    let write = Write::Copy {
        count: transfer.from.ids.len(),
        to: transfer.to.clone(),
    };
    answer("copy", client.copy_messages(transfer), |receipt| {
        Response::Wrote(write, receipt)
    })
}

/// A message, read.
fn read(client: &mut MailClient, message: &MessageRef) -> Response {
    let read = client.read_message(message);
    answer("read message", read, |message| {
        Response::Message(Box::new(message))
    })
}

/// A draft sent or saved.
fn submit(client: &mut MailClient, draft: &Draft, submit: Submit) -> Response {
    let action = match submit {
        Submit::Send => "send",
        Submit::SaveDraft => "save draft",
    };
    answer(action, client.submit(draft, submit), |receipt| {
        Response::Submitted(submit, receipt)
    })
}

/// A delete, which moves to the trash or deletes for good.
fn delete(client: &mut MailClient, selection: &Selection) -> Response {
    let write = Write::Delete {
        count: selection.ids.len(),
    };
    answer("delete", client.delete_messages(selection), |receipt| {
        Response::Wrote(write, receipt)
    })
}

/// A create.
fn create_mailbox(client: &mut MailClient, name: &str) -> Response {
    mailbox_change(client.create_mailbox(name), format!("Created {name}"))
}

/// A mailbox delete.
fn delete_mailbox(client: &mut MailClient, id: &str) -> Response {
    mailbox_change(client.delete_mailbox(id), "Deleted the mailbox".to_owned())
}

/// A rename.
fn rename_mailbox(client: &mut MailClient, rename: &MailboxRename) -> Response {
    let renamed = client.rename_mailbox(&rename.mailbox, &rename.name);
    mailbox_change(renamed, format!("Renamed to {}", rename.name))
}

/// A mailbox create, rename or delete, answered with what to say.
fn mailbox_change(result: Result<()>, said: String) -> Response {
    answer("change mailbox", result, |()| {
        Response::MailboxesChanged(said)
    })
}

/// A template, answered as a draft ready to edit. Without a connection it is made from what is
/// kept.
fn template(client: &mut MailClient, opening: Opening) -> Response {
    let Opening {
        kind,
        source,
        offline,
    } = opening;
    let asked = (!offline).then(|| client.template(&kind, source.as_ref()));
    let template = match asked {
        Some(Err(error)) if Reach::of(&error) == Reach::Refused => Err(error),
        Some(Ok(template)) => Ok(template),
        Some(Err(_)) | None => client.offline_template(&kind, source.as_ref()),
    };
    answer("prepare message", template, |t| {
        Response::Template(Box::new(Draft::from_template(kind, t)))
    })
}

/// Attachments written, answered with their paths and what follows.
fn download(client: &mut MailClient, download: &Download) -> Response {
    let paths =
        client.download_attachments(&download.message, download.only.as_deref(), &download.dir);
    answer("download attachments", paths, |paths| {
        Response::Downloaded(paths, download.then)
    })
}
