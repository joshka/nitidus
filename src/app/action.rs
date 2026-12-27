//! Everything a key can ask for, grouped by what it acts on. The keymap maps keys to these, and
//! each group is performed by the module that owns it.

use crate::ui::movement::Movement;

/// An action.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    /// App-wide actions.
    General(General),

    /// Moving focus between panes.
    Focus(FocusMove),

    /// Moving the focused pane's selection or scroll.
    Move(Movement),

    /// Acting on the envelope list itself.
    List(ListAction),

    /// Triage: flags, archive, delete, move, copy.
    Triage(Triage),

    /// Starting a draft.
    Compose(ComposeAction),

    /// Reading beyond the text: attachments, links, source.
    Read(ReadAction),

    /// Managing mailboxes.
    Mailbox(MailboxAction),

    /// Acting on the draft under review.
    Draft(DraftAction),
}

/// App-wide actions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum General {
    /// Quit.
    Quit,

    /// Show the key reference.
    Help,

    /// List the open mailbox again.
    Refresh,

    /// Search the open mailbox.
    Search,

    /// Search every mailbox.
    SearchEverywhere,

    /// Switch account.
    Accounts,

    /// Switch between the date and thread views.
    ToggleThreads,

    /// Switch between two-line and one-line rows.
    ToggleCompact,

    /// Switch between the reader beside the list and below it.
    ToggleLayout,
    /// Switch between tidied subjects and subjects as sent.
    ToggleSubjects,
    /// Save the active search as a view.
    SaveView,
    /// Take back the last triage action or send.
    Undo,
    /// Do again what undo last took back.
    Redo,
    /// Find a command, mailbox, person or message by typing.
    Palette,

    /// Pick a theme, trying each on as it is highlighted.
    Theme,

    /// Wait for a second key saying where to go.
    Go,
    /// Go through the mailbox one message at a time.
    ToggleFocus,
    /// Fold notifications and conversations into one row each, or list them all.
    ToggleBundles,

    /// Unfold the selected bundle, or fold it again.
    ToggleFold,

    /// Wrap messages to the reading width, or to the whole pane.
    ToggleWidth,

    /// Keep the sidebar in view, or only while it has the keys.
    ToggleSidebar,

    /// Show the focused pane alone, or every pane again.
    ToggleZoom,

    /// Step back: close the source, show every pane, leave the reader, clear marks, then clear the
    /// search.
    Back,
}

/// A focus move between the sidebar, the list and the reader.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FocusMove {
    /// The next pane, wrapping.
    Next,

    /// The previous pane, wrapping.
    Previous,

    /// The pane to the left.
    Left,

    /// The pane to the right.
    Right,
}

/// Actions on the envelope list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ListAction {
    /// Open the selected message in the reader.
    Open,

    /// Mark the selected message and move on.
    ToggleMark,

    /// Mark every message, or clear the marks.
    MarkAll,

    /// Mark every message like the selected one, by a likeness picked from a list.
    MarkSimilar,

    /// Read the next message, from the reader.
    NextMessage,

    /// Read the previous message, from the reader.
    PreviousMessage,
}

/// Triage on the marked messages, else the selected one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Triage {
    /// Toggle read.
    ToggleSeen,

    /// Mark read, whatever the messages were.
    MarkRead,

    /// Mark unread, whatever the messages were.
    MarkUnread,

    /// Toggle the flag.
    ToggleFlag,

    /// Move to the archive mailbox.
    Archive,

    /// Move to the trash, or delete for good from inside it.
    Delete,

    /// Report as spam, or as wanted from inside the junk mailbox.
    Spam,

    /// Hide until a time picked from a list, or show a hidden message again.
    Later,

    /// Mute the conversation, or unmute it.
    Mute,

    /// Make a rule from the selected message.
    MakeRule,

    /// Run the rules on the open mailbox.
    RunRules,

    /// Move to a mailbox picked from a list.
    MoveTo,

    /// Copy to a mailbox picked from a list.
    CopyTo,

    /// Put a label on the selection, or take one off.
    Label,
}

/// Starting a draft.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ComposeAction {
    /// A new message.
    New,

    /// Reply to the sender.
    Reply,

    /// Reply to the sender from under the message.
    QuickReply,

    /// Reply to everyone.
    ReplyAll,

    /// Forward.
    Forward,

    /// Open a saved draft again.
    EditDraft,

    /// List the drafts waiting to be sent.
    Scheduled,
}

/// Reading beyond the message text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReadAction {
    /// Open the attachments with the system's opener.
    OpenAttachments,

    /// Save the attachments to the downloads directory.
    SaveAttachments,

    /// Do what the message most likely wants: answer its invitation, copy its code or open its
    /// page.
    Suggested,

    /// Open the page that ends the subscription, after asking.
    Unsubscribe,

    /// Pick a link to open.
    Links,

    /// Open the link with this number.
    Link(u8),

    /// Open the HTML part in a browser.
    Browser,

    /// Ask the web for the images the message points to.
    Images,

    /// Show or hide the raw source.
    Source,

    /// Find text in the message.
    Find,

    /// Show the whole conversation, or the message alone.
    Conversation,

    /// Show the conversation beside the message.
    Drawer,

    /// Wait for a second key saying which part to copy to the clipboard.
    Copy,

    /// Scroll the message, whichever pane has focus.
    Scroll(Movement),
}

/// Managing mailboxes, from the sidebar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MailboxAction {
    /// Create a mailbox.
    Create,

    /// Rename the open mailbox.
    Rename,

    /// Delete the open mailbox.
    Delete,
}

/// Acting on the draft under review.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DraftAction {
    /// Send it.
    Send,

    /// Send it at a time picked from a list.
    SendLater,

    /// Save it to the drafts mailbox.
    Save,

    /// Edit it again.
    Edit,

    /// Attach a file.
    Attach,

    /// Take an attachment off again.
    Detach,

    /// Change which address it goes out from.
    From,

    /// Change who it goes to.
    To,

    /// Change who gets a copy.
    Cc,

    /// Change who gets a copy without the others knowing.
    Bcc,

    /// Discard it, after asking.
    Discard,
}
