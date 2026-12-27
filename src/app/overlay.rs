//! The floating panel taking keys, what its answer is for, and acting on that answer.

use std::path::PathBuf;

use jiff::Timestamp;
use ratatui::crossterm::event::KeyEvent;

use super::App;
use super::finder::Found;
use super::masked::MaskedChoice;
use super::outbox::Scheduled;
use super::quick_reply::QuickReply;
use super::recipients::Header;
use super::rules::MakingRule;
use super::when::{Choice, Waits};
use crate::calendar::Write;
use crate::cli::ThemeChoice;
use crate::mail::{MaskedAddress, Placed, Selection};
use crate::model::{Query, Rule};
use crate::ui::agenda::AgendaPanel;
use crate::ui::overlay::{Confirm, EventForm, Outcome, Picker, Prompt, Recipients};
use crate::ui::reader::Drawer;
use crate::worker::AfterDownload;

/// A floating panel.
pub enum Overlay {
    /// The key reference; any key closes it.
    Help,

    /// A list to pick from.
    Picker(Picker<String>, PickFor),

    /// Commands, places, people and searches, by name.
    Finder(Picker<Found>),

    /// Where a second key goes, after `g`.
    Go,

    /// The palettes, the highlighted one shown on the screen itself.
    Theme(Picker<ThemeChoice>),

    /// Which part of the message to copy, after `Y`.
    Copy,

    /// What to answer an invitation.
    Answer,

    /// Groups of messages to mark, by id.
    Similar(Picker<Vec<String>>),

    /// Mailboxes to label the selection with, and where its messages are.
    Labels(Picker<String>, Vec<Placed>),

    /// Attachments to open or save, by id; `None` for all.
    Attachment(Picker<Option<String>>, AfterDownload),

    /// A rule being made.
    Rule(MakingRule),

    /// Messages waiting to be sent.
    Scheduled(Picker<Scheduled>),

    /// The address book, or what can be done with one contact.
    Contacts(Picker<Found>),

    /// What is coming up.
    Agenda(AgendaPanel),

    /// An event being filled in.
    Event(EventForm),

    /// A task being filled in.
    Task(EventForm),

    /// Masked addresses.
    Masked(Picker<MaskedAddress>),

    /// What to do with a masked address.
    MaskedChoice(Picker<MaskedChoice>, MaskedAddress),

    /// The addresses of a draft's header, being typed.
    Recipients(Recipients, Header),

    /// The addresses a draft can go out from.
    Sender(Picker<String>),

    /// A reply typed under its message.
    QuickReply(Box<QuickReply>),

    /// The conversation, beside the message it belongs to.
    Conversation(Drawer),

    /// An attachment to take off the draft.
    Detach(Picker<PathBuf>),

    /// Times to pick from.
    When(Picker<Choice>, Waits),

    /// A line of text to type.
    Prompt(Prompt, PromptFor),

    /// A yes/no question.
    Confirm(Confirm, ConfirmFor),
}

impl Overlay {
    /// Whether the screen behind fades. Not while the message a quick reply or the
    /// conversation is beside is being read, nor while
    /// a theme is tried on it, nor for the hints between two keys, where it would
    /// flash.
    pub(super) const fn dims_the_screen(&self) -> bool {
        !matches!(
            self,
            Self::QuickReply(_) | Self::Conversation(_) | Self::Theme(_) | Self::Go | Self::Copy
        )
    }
}

/// What a picked item is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PickFor {
    /// The mailbox to move the selection to.
    MoveTo,

    /// The mailbox to copy the selection to.
    CopyTo,

    /// The account to switch to.
    Account,

    /// A link to open.
    Link,

    /// A downloaded attachment to open.
    File,

    /// Text to copy, by what it is called.
    Copy(&'static str),
}

/// What typed text is for.
pub enum PromptFor {
    /// A search of the open mailbox, which showed the results of this one before.
    Search(Option<Query>),

    /// Text to find in the message.
    Find,

    /// A time.
    When(Waits),

    /// The name to save the active search under.
    SaveView,

    /// The name of a mailbox to create.
    CreateMailbox,

    /// The new name of the mailbox with this id.
    RenameMailbox(String),

    /// A file to attach to the draft.
    Attach,

    /// What a new masked address is for.
    MaskedAddress,
}

/// What a yes is for.
pub enum ConfirmFor {
    /// Deleting these messages for good, from the trash.
    DeleteForever(Vec<Selection>),

    /// Deleting the mailbox with this id.
    DeleteMailbox(String),

    /// Opening this unsubscribe page.
    Unsubscribe(String),

    /// Running these rules on the open mailbox.
    RunRules(Vec<Rule>),

    /// Sending a draft that speaks of an attachment it doesn't have, at a time or now.
    Unattached(Option<Timestamp>),

    /// Throwing the draft away.
    Discard,

    /// Writing this to a calendar.
    Calendar(Write),
}

impl App {
    /// Gives `key` to the open panel, which stays open, closes, or answers.
    #[expect(clippy::too_many_lines, reason = "one arm per overlay")]
    pub(super) fn on_overlay_key(&mut self, overlay: Overlay, key: KeyEvent) {
        match overlay {
            Overlay::Help => {}
            Overlay::Picker(picker, purpose) => self.on_picker_key(picker, purpose, key),
            Overlay::Finder(picker) => self.on_finder_key(picker, key),
            Overlay::Theme(picker) => self.on_theme_key(picker, key),
            Overlay::Go => self.on_go_key(key),
            Overlay::Copy => self.on_copy_key(key),
            Overlay::Answer => self.on_answer_key(key),
            Overlay::Labels(picker, placed) => self.on_label_key(picker, placed, key),
            Overlay::Similar(picker) => self.on_similar_key(picker, key),
            Overlay::Attachment(picker, then) => self.on_attachment_key(picker, then, key),
            Overlay::Rule(making) => self.on_rule_key(making, key),
            Overlay::Scheduled(picker) => self.on_scheduled_key(picker, key),
            Overlay::Contacts(picker) => self.on_contacts_key(picker, key),
            Overlay::Agenda(panel) => self.on_agenda_key(panel, key),
            Overlay::Event(form) => self.on_event_key(form, key),
            Overlay::Task(form) => self.on_task_key(form, key),
            Overlay::Masked(picker) => self.on_masked_key(picker, key),
            Overlay::MaskedChoice(picker, address) => {
                self.on_masked_choice_key(picker, address, key);
            }
            Overlay::Recipients(field, header) => self.on_recipients_key(field, header, key),
            Overlay::Sender(picker) => self.on_sender_key(picker, key),
            Overlay::QuickReply(reply) => self.on_quick_reply_key(reply, key),
            Overlay::Conversation(drawer) => self.on_drawer_key(drawer, key),
            Overlay::Detach(picker) => self.on_detach_key(picker, key),
            Overlay::When(picker, waits) => self.on_when_key(picker, waits, key),
            Overlay::Prompt(prompt, purpose) => self.on_prompt_key(prompt, purpose, key),
            Overlay::Confirm(confirm, purpose) => self.on_confirm_key(confirm, purpose, key),
        }
    }

    /// A key for the picker.
    fn on_picker_key(&mut self, mut picker: Picker<String>, purpose: PickFor, key: KeyEvent) {
        match picker.handle(key) {
            Outcome::Open => self.overlay = Some(Overlay::Picker(picker, purpose)),
            Outcome::Cancelled => {}
            Outcome::Done(choice) => self.picked(purpose, &choice),
        }
    }

    /// A key for the picker of similar messages.
    fn on_similar_key(&mut self, mut picker: Picker<Vec<String>>, key: KeyEvent) {
        match picker.handle(key) {
            Outcome::Open => self.overlay = Some(Overlay::Similar(picker)),
            Outcome::Cancelled => {}
            Outcome::Done(ids) => self.list.mark(ids),
        }
    }

    /// A key for the picker of drafts waiting to be sent.
    fn on_scheduled_key(&mut self, mut picker: Picker<Scheduled>, key: KeyEvent) {
        match picker.handle(key) {
            Outcome::Open => self.overlay = Some(Overlay::Scheduled(picker)),
            Outcome::Cancelled => {}
            Outcome::Done(which) => self.unschedule(which),
        }
    }

    /// A key for the prompt.
    fn on_prompt_key(&mut self, mut prompt: Prompt, purpose: PromptFor, key: KeyEvent) {
        match prompt.handle(key) {
            Outcome::Open => {
                let search = matches!(purpose, PromptFor::Search(_));
                let search = search.then(|| prompt.text().to_owned());
                self.overlay = Some(Overlay::Prompt(prompt, purpose));
                if let Some(text) = search {
                    self.preview_search(&text);
                }
            }
            Outcome::Cancelled => {
                if let PromptFor::Search(before) = purpose {
                    self.end_preview(before);
                }
            }
            Outcome::Done(text) => self.prompted(purpose, text),
        }
    }

    /// A key for the question.
    fn on_confirm_key(&mut self, confirm: Confirm, purpose: ConfirmFor, key: KeyEvent) {
        match Confirm::handle(key) {
            Outcome::Open => self.overlay = Some(Overlay::Confirm(confirm, purpose)),
            Outcome::Cancelled => {}
            Outcome::Done(()) => self.confirmed(purpose),
        }
    }

    /// Acts on a picked item.
    fn picked(&mut self, purpose: PickFor, choice: &str) {
        match purpose {
            PickFor::MoveTo => self.move_to(choice),
            PickFor::CopyTo => self.copy_to(choice),
            PickFor::Account => self.switch_account(choice),
            PickFor::Link | PickFor::File => self.open_target(choice),
            PickFor::Copy(name) => self.copy(name, choice),
        }
    }

    /// Acts on typed text.
    fn prompted(&mut self, purpose: PromptFor, text: String) {
        match purpose {
            PromptFor::Search(_) => self.search_for(text),
            PromptFor::Find => self.reader.find(&text),
            PromptFor::When(waits) => self.when_typed(waits, &text),
            PromptFor::SaveView => self.save_view(&text),
            PromptFor::CreateMailbox => self.create_mailbox(text),
            PromptFor::RenameMailbox(mailbox) => self.rename_mailbox(mailbox, text),
            PromptFor::Attach => self.attach(&text),
            PromptFor::MaskedAddress => self.make_masked(&text),
        }
    }

    /// Acts on a yes.
    fn confirmed(&mut self, purpose: ConfirmFor) {
        match purpose {
            ConfirmFor::DeleteForever(selections) => self.send_delete(selections),
            ConfirmFor::DeleteMailbox(mailbox) => self.delete_mailbox(mailbox),
            ConfirmFor::Unsubscribe(link) => self.unsubscribe(&link),
            ConfirmFor::RunRules(rules) => self.run_rules(&rules),
            ConfirmFor::Unattached(when) => self.send_checked(when),
            ConfirmFor::Discard => self.discard_draft(),
            ConfirmFor::Calendar(write) => self.write_calendar(write),
        }
    }
}
