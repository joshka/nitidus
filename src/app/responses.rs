//! Folding worker answers back into the screen.

use itertools::Itertools as _;

use super::masked::Masks;
use super::triage::plural;
use super::{App, Awaiting};
use crate::mail::{DeleteAction, Draft, Message, MessageRef, Receipt};
use crate::worker::{BringBack, Failure, ListingPurpose, Reach, Response, Ticket, Write};

/// What is asked for without the user wanting it just then, so a failure needs no mention.
const UNASKED: [&str; 4] = [
    "count",
    "ask for masked addresses",
    "read contacts",
    "read images",
];

impl Awaiting {
    /// Whether nobody is waiting to see it, so a failure needs no mention.
    fn is_quiet(&self) -> bool {
        match self {
            Self::Ahead(_) => true,
            Self::Listing(listing) => matches!(
                listing.purpose,
                ListingPurpose::Check | ListingPurpose::Pass | ListingPurpose::Stock
            ),
            Self::Errand(_)
            | Self::Hold(_)
            | Self::HeldMail
            | Self::TakenBack
            | Self::BringBack(_)
            | Self::Labels(_)
            | Self::QuickReply
            | Self::LetterTo(_)
            | Self::Read(_) => false,
        }
    }
}

impl App {
    /// Folds in the answer to the request with `ticket`.
    #[expect(clippy::too_many_lines, reason = "one line per response")]
    pub(super) fn on_response(&mut self, ticket: Ticket, response: Response) {
        let settles = self.awaiting.remove(&ticket);
        self.hear(&response);
        match response {
            Response::Accounts(accounts) => self.pick_account(accounts),
            Response::Mailboxes(mailboxes) => self.mailboxes_listed(mailboxes),
            Response::Counts(mailboxes) => self.mailboxes_counted(mailboxes),
            Response::Envelopes(page) => {
                if let Some(Awaiting::Listing(listing)) = settles {
                    self.listed(ticket, &listing, page);
                }
            }
            Response::Message(message) => self.message_arrived(settles.as_ref(), *message),
            Response::Source(message, source) => self.source_read(&message, source),
            Response::Pictures(message, arrived) => self.pictures_arrived(&message, arrived),
            Response::RemotePictures(message, arrived) => {
                self.remote_pictures_arrived(&message, arrived);
            }
            Response::MailChanged => self.last_check = None,
            Response::Labels(placed) => self.pick_label(placed),
            Response::Wrote(write, receipt) => self.wrote(settles.as_ref(), &write, &receipt),
            Response::BroughtBack(back, count) => self.brought_back(back, count),
            Response::Finished => self.finished(settles.as_ref()),
            Response::MailboxesChanged(said) => self.mailboxes_changed(said),
            Response::Cleared(cleared) => self.others_cleared(&cleared),
            Response::Template(draft) => self.template_arrived(settles.as_ref(), *draft),
            Response::Submitted(submit, receipt) => {
                self.submitted(settles.as_ref(), submit, &receipt);
            }
            Response::Contacts(contacts) => self.contacts_read(contacts),
            Response::Masks(true) => self.masks = Masks::Offered,
            Response::Masks(false) => self.masks = Masks::Missing,
            Response::MaskedAddresses(addresses) => self.pick_masked(addresses),
            Response::MaskedMade(address) => self.masked_made(&address),
            Response::MaskedSet(address, state) => self.masked_set(&address, state),
            Response::Held(mail) => self.offered(settles.as_ref(), mail),
            Response::HeldMail(mail) => self.pick_scheduled(mail),
            Response::Released(message) => self.released(message),
            Response::Downloaded(paths, then) => self.downloaded(paths, then),
            Response::Failed(failure) => self.failed(settles, &failure),
        }
    }

    /// A draft's template arrived, for a reply box, for someone already picked, or to be written in
    /// the editor.
    fn template_arrived(&mut self, settles: Option<&Awaiting>, mut draft: Draft) {
        self.answer_as_addressed(&mut draft);
        if let Some(Awaiting::QuickReply) = settles {
            self.reply_ready(draft);
        } else if let Some(Awaiting::LetterTo(address)) = settles {
            self.letter_ready(address, draft);
        } else if let Some(Awaiting::TakenBack) = settles {
            self.taken_back(draft);
        } else {
            self.draft_ready(draft);
        }
    }

    /// A message arrived, selected or fetched ahead.
    fn message_arrived(&mut self, settles: Option<&Awaiting>, message: Message) {
        if let Some(Awaiting::Read(asked)) = settles {
            self.message_read(asked, message);
        } else if let Some(Awaiting::Ahead(asked)) = settles {
            self.fetched_ahead(asked, Some(&message));
        }
    }

    /// A source arrived; one for a message no longer selected is dropped.
    fn source_read(&mut self, message: &MessageRef, source: String) {
        if self.current_message().as_ref() == Some(message) {
            self.reader.set_source(source);
        }
    }

    /// A write finished. A move or delete was announced when it left the screen, so it is only
    /// mentioned again when there is something to add.
    fn wrote(&mut self, settles: Option<&Awaiting>, write: &Write, receipt: &Receipt) {
        let copied = matches!(write, Write::Copy { .. });
        let announced = matches!(settles, Some(Awaiting::Errand(_))) && !copied;
        if let Some(&Awaiting::Errand(id)) = settles {
            self.errand_done(id, receipt);
        }
        let all_went = receipt.errors.is_empty();
        let said = describe(&self.labeled(write), receipt);
        match said {
            Some(_) if announced && all_went && !receipt.queued => {}
            Some(said) => self.report(said, receipt),
            None if all_went => {}
            None => self.report("Updated".into(), receipt),
        }
        if !all_went {
            self.show_list();
        }
    }

    /// Messages an undo asked for were moved back.
    fn brought_back(&mut self, back: BringBack, count: usize) {
        if count == 0 {
            self.error("Too late to undo: the messages have moved on");
        } else {
            self.info(format!("Put back {count} message{}", plural(count)));
        }
        self.check_mailbox(back.transfer.from.mailbox);
        self.check_mailbox(back.transfer.to);
    }

    /// A second attempt at an errand went through.
    fn finished(&mut self, settles: Option<&Awaiting>) {
        if let Some(&Awaiting::Errand(id)) = settles {
            self.errand_finished(id);
        }
    }

    /// `write` with its destination named by label, not id (Maildir ids are paths).
    fn labeled(&self, write: &Write) -> Write {
        let label = |id: &String| {
            let mailbox = self
                .sidebar
                .mailboxes()
                .iter()
                .find(|mailbox| &mailbox.id == id);
            mailbox.map_or_else(|| id.clone(), |mailbox| mailbox.label().to_owned())
        };
        match write {
            Write::Move { count, to } => Write::Move {
                count: *count,
                to: label(to),
            },
            Write::Copy { count, to } => Write::Copy {
                count: *count,
                to: label(to),
            },
            Write::Flag | Write::Delete { .. } => write.clone(),
        }
    }

    /// Says what `said` reports, noting a queued write and naming each failed item.
    pub(super) fn report(&mut self, said: String, receipt: &Receipt) {
        let said = if receipt.queued && !said.contains("sync") {
            format!("{said} (queued for sync)")
        } else {
            said
        };
        if receipt.errors.is_empty() {
            self.info(said);
            return;
        }
        let count = receipt.errors.len();
        let failed = receipt.errors.iter().join("; ");
        self.error(format!("{said}, but {count} failed: {failed}"));
    }

    /// A request failed: put right what counted on it, and show the error with its causes unless
    /// nobody was waiting for it.
    fn failed(&mut self, settles: Option<Awaiting>, failure: &Failure) {
        let offline = failure.reach != Reach::Refused;
        match &settles {
            Some(Awaiting::Labels(ids)) if offline => return self.pick_label_offline(ids),
            Some(Awaiting::HeldMail) if offline => return self.pick_scheduled(Vec::new()),
            Some(Awaiting::Hold(id)) => return self.offer_failed(*id, failure),
            _ => {}
        }
        let explained = self.explain_empty_list(settles.as_ref(), failure);
        let quiet = match &settles {
            _ if explained => true,
            Some(settles) => settles.is_quiet(),
            None => UNASKED.contains(&failure.action),
        };
        if self.will_try_again(settles.as_ref(), failure.reach) {
            self.info(match failure.action {
                "send" => "Couldn't reach the server; the message goes out once it answers",
                _ => "Offline: this goes out once there is a connection",
            });
        } else if !quiet {
            self.error(format!("{}: {}", failure.action, failure.error));
        }
        if let Some(settles) = settles {
            self.put_right(settles, failure.reach);
        }
    }

    /// Whether what failed is kept for another try.
    fn will_try_again(&self, settles: Option<&Awaiting>, reach: Reach) -> bool {
        match settles {
            Some(&Awaiting::Errand(id)) => self.outbox.keeps(id, reach),
            _ => false,
        }
    }

    /// Undoes on screen what a failed request was going to do, or keeps it for another try.
    fn put_right(&mut self, settles: Awaiting, reach: Reach) {
        match settles {
            Awaiting::Errand(id) => self.errand_failed(id, reach),
            Awaiting::BringBack(back) if reach != Reach::Refused => self.bring_back_later(back),
            Awaiting::BringBack(_)
            | Awaiting::Hold(_)
            | Awaiting::HeldMail
            | Awaiting::TakenBack
            | Awaiting::Labels(_)
            | Awaiting::LetterTo(_) => {}
            Awaiting::QuickReply => self.reply_failed(),
            Awaiting::Read(asked) => self.read_failed(&asked),
            Awaiting::Ahead(asked) => self.fetched_ahead(&asked, None),
            Awaiting::Listing(listing) => self.listing_failed(&listing),
        }
    }
}

/// What a write did, for the status bar; `None` for a flag change, which shows in the list.
fn describe(write: &Write, receipt: &Receipt) -> Option<String> {
    match write {
        Write::Flag => None,
        Write::Move { count, to } => {
            Some(format!("Moved {count} message{} to {to}", plural(*count)))
        }
        Write::Copy { count, to } => {
            Some(format!("Copied {count} message{} to {to}", plural(*count)))
        }
        Write::Delete { count } if receipt.action == Some(DeleteAction::MovedToTrash) => {
            Some(format!("Moved to trash: {count} message{}", plural(*count)))
        }
        Write::Delete { count } => Some(format!("Deleted {count} message{}", plural(*count))),
    }
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    #[rstest]
    #[case::flag(Write::Flag, None, None)]
    #[case::move_one(Write::Move { count: 1, to: "Archive".into() }, None, Some("Moved 1 message to Archive"))]
    #[case::copy_many(Write::Copy { count: 3, to: "Work".into() }, None, Some("Copied 3 messages to Work"))]
    #[case::to_trash(Write::Delete { count: 2 }, Some(DeleteAction::MovedToTrash), Some("Moved to trash: 2 messages"))]
    #[case::for_good(Write::Delete { count: 1 }, Some(DeleteAction::Deleted), Some("Deleted 1 message"))]
    fn a_write_is_described_from_its_receipt(
        #[case] write: Write,
        #[case] action: Option<DeleteAction>,
        #[case] said: Option<&str>,
    ) {
        let receipt = Receipt {
            action,
            ..Receipt::default()
        };

        assert_eq!(describe(&write, &receipt).as_deref(), said);
    }
}
