//! Which key does what, as tables. Key dispatch, the status bar's hints and the help sheet all
//! read these tables, so a binding changes in one place.

mod fastmail;

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;

use anyhow::{Context as _, Result, bail};
use itertools::Itertools as _;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use super::action::{
    Action, ComposeAction, DraftAction, FocusMove, General, ListAction, MailboxAction, ReadAction,
    Triage,
};
use crate::settings::{KeyStyle, Keys};
use crate::ui::help::HelpSection;
use crate::ui::movement::Movement;

/// A key, as bindings name it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Key {
    /// The key code; Shift is part of a letter's case.
    code: KeyCode,

    /// Whether Control is held.
    ctrl: bool,
}

/// A character key.
const fn ch(c: char) -> Key {
    Key {
        code: KeyCode::Char(c),
        ctrl: false,
    }
}

/// A character key with Control.
const fn ctrl(c: char) -> Key {
    Key {
        code: KeyCode::Char(c),
        ctrl: true,
    }
}

/// A named key.
const fn named(code: KeyCode) -> Key {
    Key { code, ctrl: false }
}

/// Keys bound to an action.
pub struct Binding {
    /// The keys, the first being the one hints and help show.
    keys: &'static [Key],

    /// The action.
    action: Action,
}

/// Binds `keys` to `action`.
const fn bind(keys: &'static [Key], action: Action) -> Binding {
    Binding { keys, action }
}

/// Where keys are read, which decides the tables consulted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Context {
    /// The sidebar has focus.
    Sidebar,

    /// The envelope list has focus.
    List,

    /// The envelope list has focus with messages marked; keys are the list's, hints differ.
    Marked,

    /// The reader has focus.
    Reader,

    /// Going through messages one at a time; keys are the reader's, hints differ.
    OneByOne,

    /// A draft is under review.
    Draft,
}

// Per thread, as only the screen's thread reads keys and tests must not share them.
thread_local! {
    /// The user's own keys, tried before the tables.
    static CUSTOM: RefCell<Vec<(Key, Action)>> = const { RefCell::new(Vec::new()) };

    /// Whose keys the tables follow.
    static STYLE: Cell<KeyStyle> = const { Cell::new(KeyStyle::Nitidus) };
}

/// Keys that work in every pane.
const GLOBAL: &[Binding] = &[
    bind(&[ch('q')], Action::General(General::Quit)),
    bind(&[ch('?')], Action::General(General::Help)),
    bind(&[ctrl('r')], Action::General(General::Refresh)),
    bind(&[ch('/')], Action::General(General::Search)),
    bind(&[ch('\\')], Action::General(General::SearchEverywhere)),
    bind(&[ch('A')], Action::General(General::Accounts)),
    bind(&[ch('T')], Action::General(General::ToggleThreads)),
    bind(&[ch('C')], Action::General(General::ToggleCompact)),
    bind(&[ch('W')], Action::General(General::ToggleLayout)),
    bind(&[ch('Z')], Action::General(General::ToggleZoom)),
    bind(&[ch('|')], Action::General(General::ToggleSidebar)),
    bind(&[ch('=')], Action::General(General::ToggleWidth)),
    bind(&[ch('t')], Action::General(General::ToggleSubjects)),
    bind(&[ch('v')], Action::General(General::SaveView)),
    bind(&[ch('u')], Action::General(General::Undo)),
    bind(&[ch('&')], Action::General(General::Redo)),
    bind(&[ch(':'), ctrl('k')], Action::General(General::Palette)),
    bind(&[ch('P')], Action::General(General::Theme)),
    bind(&[ch('g')], Action::General(General::Go)),
    bind(&[ch('i')], Action::General(General::ToggleFocus)),
    bind(&[ch('b')], Action::General(General::ToggleBundles)),
    bind(&[ch('z')], Action::General(General::ToggleFold)),
    bind(&[named(KeyCode::Esc)], Action::General(General::Back)),
    bind(&[ch('c')], Action::Compose(ComposeAction::New)),
    bind(&[ch('O')], Action::Compose(ComposeAction::Scheduled)),
];

/// Moving selections and focus, in every pane.
const NAVIGATION: &[Binding] = &[
    bind(
        &[ch('j'), named(KeyCode::Down)],
        Action::Move(Movement::Down),
    ),
    bind(&[ch('k'), named(KeyCode::Up)], Action::Move(Movement::Up)),
    bind(&[named(KeyCode::Home)], Action::Move(Movement::Top)),
    bind(
        &[ch('G'), named(KeyCode::End)],
        Action::Move(Movement::Bottom),
    ),
    bind(
        &[named(KeyCode::PageDown)],
        Action::Move(Movement::PageDown),
    ),
    bind(&[named(KeyCode::PageUp)], Action::Move(Movement::PageUp)),
    bind(&[named(KeyCode::Tab)], Action::Focus(FocusMove::Next)),
    bind(
        &[named(KeyCode::BackTab)],
        Action::Focus(FocusMove::Previous),
    ),
    bind(
        &[ch('h'), named(KeyCode::Left)],
        Action::Focus(FocusMove::Left),
    ),
    bind(
        &[ch('l'), named(KeyCode::Right)],
        Action::Focus(FocusMove::Right),
    ),
];

/// Keys of the sidebar.
const SIDEBAR: &[Binding] = &[
    bind(&[named(KeyCode::Enter)], Action::Focus(FocusMove::Right)),
    bind(&[ch('n')], Action::Mailbox(MailboxAction::Create)),
    bind(&[ch('R')], Action::Mailbox(MailboxAction::Rename)),
    bind(&[ch('D')], Action::Mailbox(MailboxAction::Delete)),
];

/// Keys of the envelope list.
const LIST: &[Binding] = &[
    bind(&[named(KeyCode::Enter)], Action::List(ListAction::Open)),
    bind(&[ch('x'), ch(' ')], Action::List(ListAction::ToggleMark)),
    bind(&[ch('V')], Action::List(ListAction::MarkAll)),
    bind(&[ch('*')], Action::List(ListAction::MarkSimilar)),
];

/// Keys of the reader.
const READER: &[Binding] = &[
    bind(&[ch(' ')], Action::Move(Movement::PageDown)),
    bind(&[ch('n')], Action::List(ListAction::NextMessage)),
    bind(&[ch('p')], Action::List(ListAction::PreviousMessage)),
];

/// Keys acting on messages, from the list or the reader.
const MESSAGE: &[Binding] = &[
    bind(&[ch('s')], Action::Triage(Triage::ToggleSeen)),
    bind(&[ch('I')], Action::Triage(Triage::MarkRead)),
    bind(&[ch('N')], Action::Triage(Triage::MarkUnread)),
    bind(&[ch('f')], Action::Triage(Triage::ToggleFlag)),
    bind(&[ch('a')], Action::Triage(Triage::Archive)),
    bind(&[ch('d')], Action::Triage(Triage::Delete)),
    bind(&[ch('!')], Action::Triage(Triage::Spam)),
    bind(&[ch('w')], Action::Triage(Triage::Later)),
    bind(&[ch('~')], Action::Triage(Triage::Mute)),
    bind(&[ch('M')], Action::Triage(Triage::MakeRule)),
    bind(&[ch('X')], Action::Triage(Triage::RunRules)),
    bind(&[ch('m')], Action::Triage(Triage::MoveTo)),
    bind(&[ch('y')], Action::Triage(Triage::CopyTo)),
    bind(&[ch('+')], Action::Triage(Triage::Label)),
    bind(&[ch('r')], Action::Compose(ComposeAction::Reply)),
    bind(&[ch('R')], Action::Compose(ComposeAction::ReplyAll)),
    bind(&[ch('Q')], Action::Compose(ComposeAction::QuickReply)),
    bind(&[ch('F')], Action::Compose(ComposeAction::Forward)),
    bind(&[ch('e')], Action::Compose(ComposeAction::EditDraft)),
    bind(&[ch('o')], Action::Read(ReadAction::OpenAttachments)),
    bind(&[ch('S')], Action::Read(ReadAction::SaveAttachments)),
    bind(&[ch('.')], Action::Read(ReadAction::Suggested)),
    bind(&[ch('U')], Action::Read(ReadAction::Unsubscribe)),
    bind(&[ch('L')], Action::Read(ReadAction::Links)),
    bind(&[ch('1')], Action::Read(ReadAction::Link(1))),
    bind(&[ch('2')], Action::Read(ReadAction::Link(2))),
    bind(&[ch('3')], Action::Read(ReadAction::Link(3))),
    bind(&[ch('4')], Action::Read(ReadAction::Link(4))),
    bind(&[ch('5')], Action::Read(ReadAction::Link(5))),
    bind(&[ch('6')], Action::Read(ReadAction::Link(6))),
    bind(&[ch('7')], Action::Read(ReadAction::Link(7))),
    bind(&[ch('8')], Action::Read(ReadAction::Link(8))),
    bind(&[ch('9')], Action::Read(ReadAction::Link(9))),
    bind(&[ch('B')], Action::Read(ReadAction::Browser)),
    bind(&[ch(',')], Action::Read(ReadAction::Images)),
    bind(&[ch('H')], Action::Read(ReadAction::Source)),
    bind(&[ctrl('f')], Action::Read(ReadAction::Find)),
    bind(&[ch('E')], Action::Read(ReadAction::Conversation)),
    bind(&[ctrl('e')], Action::Read(ReadAction::Drawer)),
    bind(&[ch('Y')], Action::Read(ReadAction::Copy)),
    bind(&[ch('J')], Action::Read(ReadAction::Scroll(Movement::Down))),
    bind(&[ch('K')], Action::Read(ReadAction::Scroll(Movement::Up))),
    bind(
        &[ctrl('d')],
        Action::Read(ReadAction::Scroll(Movement::PageDown)),
    ),
    bind(
        &[ctrl('u')],
        Action::Read(ReadAction::Scroll(Movement::PageUp)),
    ),
];

/// Keys of the draft review screen; nothing else applies there.
const DRAFT: &[Binding] = &[
    bind(&[ch('s'), ch('y')], Action::Draft(DraftAction::Send)),
    bind(&[ch('w')], Action::Draft(DraftAction::SendLater)),
    bind(&[ch('d')], Action::Draft(DraftAction::Save)),
    bind(
        &[ch('e'), named(KeyCode::Enter)],
        Action::Draft(DraftAction::Edit),
    ),
    bind(&[ch('a')], Action::Draft(DraftAction::Attach)),
    bind(&[ch('A')], Action::Draft(DraftAction::Detach)),
    bind(&[ch('f')], Action::Draft(DraftAction::From)),
    bind(&[ch('t')], Action::Draft(DraftAction::To)),
    bind(&[ch('c')], Action::Draft(DraftAction::Cc)),
    bind(&[ch('b')], Action::Draft(DraftAction::Bcc)),
    bind(
        &[ch('x'), ch('q'), named(KeyCode::Esc)],
        Action::Draft(DraftAction::Discard),
    ),
    bind(
        &[ch('j'), named(KeyCode::Down)],
        Action::Move(Movement::Down),
    ),
    bind(&[ch('k'), named(KeyCode::Up)], Action::Move(Movement::Up)),
];

/// A status-bar hint: the actions whose keys it shows, and what it says.
type Hint = (&'static [Action], &'static str);

/// Hints in the sidebar.
const SIDEBAR_HINTS: &[Hint] = &[
    (
        &[Action::Move(Movement::Down), Action::Move(Movement::Up)],
        "move",
    ),
    (&[Action::Focus(FocusMove::Right)], "open"),
    (&[Action::Mailbox(MailboxAction::Create)], "new"),
    (&[Action::Mailbox(MailboxAction::Rename)], "rename"),
    (&[Action::Mailbox(MailboxAction::Delete)], "delete"),
    (&[Action::General(General::Accounts)], "accounts"),
    (&[Action::General(General::Help)], "help"),
];

/// Hints in the list.
const LIST_HINTS: &[Hint] = &[
    (
        &[Action::Move(Movement::Down), Action::Move(Movement::Up)],
        "move",
    ),
    (&[Action::Compose(ComposeAction::New)], "compose"),
    (&[Action::Compose(ComposeAction::Reply)], "reply"),
    (&[Action::List(ListAction::ToggleMark)], "mark"),
    (&[Action::Triage(Triage::Archive)], "archive"),
    (&[Action::Triage(Triage::Delete)], "delete"),
    (&[Action::Triage(Triage::Later)], "later"),
    (&[Action::Triage(Triage::MoveTo)], "move"),
    (&[Action::General(General::Search)], "search"),
    (&[Action::General(General::Help)], "help"),
];

/// Hints in the list while messages are marked.
const MARKED_HINTS: &[Hint] = &[
    (&[Action::List(ListAction::ToggleMark)], "mark"),
    (&[Action::List(ListAction::MarkAll)], "all"),
    (&[Action::List(ListAction::MarkSimilar)], "alike"),
    (&[Action::Triage(Triage::ToggleSeen)], "read"),
    (&[Action::Triage(Triage::ToggleFlag)], "flag"),
    (&[Action::Triage(Triage::Archive)], "archive"),
    (&[Action::Triage(Triage::MoveTo)], "move"),
    (&[Action::Triage(Triage::Delete)], "delete"),
    (&[Action::General(General::Back)], "clear"),
];

/// Hints in the reader.
const READER_HINTS: &[Hint] = &[
    (
        &[Action::Move(Movement::Down), Action::Move(Movement::Up)],
        "scroll",
    ),
    (
        &[
            Action::List(ListAction::NextMessage),
            Action::List(ListAction::PreviousMessage),
        ],
        "next/prev",
    ),
    (&[Action::Compose(ComposeAction::Reply)], "reply"),
    (&[Action::Compose(ComposeAction::Forward)], "forward"),
    (&[Action::Read(ReadAction::OpenAttachments)], "open file"),
    (&[Action::Read(ReadAction::Links)], "links"),
    (&[Action::Read(ReadAction::Conversation)], "conversation"),
    (&[Action::Read(ReadAction::Find)], "find"),
    (&[Action::General(General::Help)], "help"),
];

/// Scrolling alone, where there is one pane and no focus to move.
const SCROLL: &[Binding] = &[
    bind(
        &[ch('j'), named(KeyCode::Down)],
        Action::Move(Movement::Down),
    ),
    bind(&[ch('k'), named(KeyCode::Up)], Action::Move(Movement::Up)),
];

/// Hints while going through messages one at a time.
const ONE_BY_ONE_HINTS: &[Hint] = &[
    (&[Action::Triage(Triage::Archive)], "archive"),
    (&[Action::Triage(Triage::Delete)], "delete"),
    (&[Action::Triage(Triage::MoveTo)], "move"),
    (&[Action::Triage(Triage::ToggleFlag)], "flag"),
    (&[Action::Compose(ComposeAction::Reply)], "reply"),
    (
        &[
            Action::List(ListAction::NextMessage),
            Action::List(ListAction::PreviousMessage),
        ],
        "skip/back",
    ),
    (&[Action::General(General::Back)], "stop"),
];

/// Hints on the draft review screen.
const DRAFT_HINTS: &[Hint] = &[
    (&[Action::Draft(DraftAction::Send)], "send"),
    (&[Action::Draft(DraftAction::SendLater)], "send later"),
    (&[Action::Draft(DraftAction::Edit)], "edit"),
    (&[Action::Draft(DraftAction::From)], "from"),
    (&[Action::Draft(DraftAction::To)], "to"),
    (&[Action::Draft(DraftAction::Cc)], "cc"),
    (&[Action::Draft(DraftAction::Bcc)], "bcc"),
    (&[Action::Draft(DraftAction::Attach)], "attach"),
    (&[Action::Draft(DraftAction::Detach)], "detach"),
    (&[Action::Draft(DraftAction::Save)], "save draft"),
    (&[Action::Draft(DraftAction::Discard)], "discard"),
];

/// One help line: the context its keys are read in, the actions, and what they do.
type HelpLine = (Context, &'static [Action], &'static str);

/// The help sheet: each section's title and lines.
const HELP: &[(&str, &[HelpLine])] = &[
    (
        "Move around",
        &[
            (
                Context::List,
                &[Action::Move(Movement::Down), Action::Move(Movement::Up)],
                "next / previous",
            ),
            (
                Context::List,
                &[Action::Move(Movement::Top), Action::Move(Movement::Bottom)],
                "first / last (also g g)",
            ),
            (
                Context::List,
                &[
                    Action::Focus(FocusMove::Next),
                    Action::Focus(FocusMove::Left),
                    Action::Focus(FocusMove::Right),
                ],
                "switch pane",
            ),
            (Context::List, &[Action::List(ListAction::Open)], "open"),
            (Context::List, &[Action::General(General::Go)], "go to…"),
            (
                Context::List,
                &[Action::General(General::Palette)],
                "find anything",
            ),
            (
                Context::List,
                &[Action::General(General::ToggleFocus)],
                "one message at a time",
            ),
            (
                Context::List,
                &[Action::General(General::Back)],
                "back / clear",
            ),
            (
                Context::Reader,
                &[
                    Action::List(ListAction::NextMessage),
                    Action::List(ListAction::PreviousMessage),
                ],
                "next / prev (reader)",
            ),
        ],
    ),
    (
        "Messages",
        &[
            (
                Context::List,
                &[
                    Action::Triage(Triage::ToggleSeen),
                    Action::Triage(Triage::ToggleFlag),
                ],
                "toggle read / flag",
            ),
            (
                Context::List,
                &[
                    Action::Triage(Triage::Archive),
                    Action::Triage(Triage::Delete),
                    Action::Triage(Triage::Spam),
                ],
                "archive / delete / spam",
            ),
            (
                Context::List,
                &[Action::Triage(Triage::Later), Action::Triage(Triage::Mute)],
                "hide until later / mute",
            ),
            (
                Context::List,
                &[
                    Action::Triage(Triage::MakeRule),
                    Action::Triage(Triage::RunRules),
                ],
                "make a rule / run rules",
            ),
            (
                Context::List,
                &[
                    Action::General(General::Undo),
                    Action::General(General::Redo),
                ],
                "undo / redo",
            ),
            (
                Context::List,
                &[
                    Action::Triage(Triage::MoveTo),
                    Action::Triage(Triage::CopyTo),
                    Action::Triage(Triage::Label),
                ],
                "move / copy / label",
            ),
            (
                Context::List,
                &[
                    Action::List(ListAction::ToggleMark),
                    Action::List(ListAction::MarkAll),
                ],
                "mark / mark all",
            ),
            (
                Context::List,
                &[Action::List(ListAction::MarkSimilar)],
                "mark messages like this",
            ),
            (
                Context::List,
                &[Action::General(General::ToggleThreads)],
                "thread view",
            ),
            (
                Context::List,
                &[Action::General(General::ToggleCompact)],
                "compact rows",
            ),
            (
                Context::List,
                &[
                    Action::General(General::ToggleLayout),
                    Action::General(General::ToggleZoom),
                    Action::General(General::ToggleSidebar),
                ],
                "reader place / alone / sidebar",
            ),
            (
                Context::List,
                &[Action::General(General::ToggleSubjects)],
                "tidy / full subjects",
            ),
            (
                Context::List,
                &[Action::General(General::ToggleFold)],
                "unfold / fold bundle",
            ),
            (
                Context::List,
                &[Action::General(General::ToggleBundles)],
                "bundle notifications",
            ),
        ],
    ),
    (
        "Write",
        &[
            (
                Context::List,
                &[Action::Compose(ComposeAction::New)],
                "compose",
            ),
            (
                Context::List,
                &[
                    Action::Compose(ComposeAction::Reply),
                    Action::Compose(ComposeAction::ReplyAll),
                ],
                "reply / reply all",
            ),
            (
                Context::List,
                &[Action::Compose(ComposeAction::QuickReply)],
                "quick reply",
            ),
            (
                Context::List,
                &[Action::Compose(ComposeAction::Forward)],
                "forward",
            ),
            (
                Context::List,
                &[Action::Compose(ComposeAction::EditDraft)],
                "edit draft",
            ),
            (
                Context::List,
                &[Action::Compose(ComposeAction::Scheduled)],
                "waiting to be sent",
            ),
        ],
    ),
    (
        "Read",
        &[
            (
                Context::List,
                &[
                    Action::Read(ReadAction::Scroll(Movement::Down)),
                    Action::Read(ReadAction::Scroll(Movement::Up)),
                ],
                "scroll from the list",
            ),
            (
                Context::List,
                &[
                    Action::Read(ReadAction::OpenAttachments),
                    Action::Read(ReadAction::SaveAttachments),
                ],
                "open / save attachments",
            ),
            (
                Context::List,
                &[
                    Action::Read(ReadAction::Conversation),
                    Action::Read(ReadAction::Drawer),
                ],
                "whole conversation / at the side",
            ),
            (
                Context::List,
                &[Action::Read(ReadAction::Find)],
                "find in the message",
            ),
            (
                Context::List,
                &[Action::General(General::ToggleWidth)],
                "reading width / whole pane",
            ),
            (
                Context::List,
                &[
                    Action::Read(ReadAction::Links),
                    Action::Read(ReadAction::Browser),
                ],
                "links / open in browser",
            ),
            (
                Context::List,
                &[Action::Read(ReadAction::Images)],
                "load images from the web",
            ),
            (
                Context::List,
                &[
                    Action::Read(ReadAction::Link(1)),
                    Action::Read(ReadAction::Link(9)),
                ],
                "first … ninth link",
            ),
            (
                Context::List,
                &[
                    Action::Read(ReadAction::Suggested),
                    Action::Read(ReadAction::Unsubscribe),
                ],
                "answer, copy code or open page / unsubscribe",
            ),
            (
                Context::List,
                &[
                    Action::Read(ReadAction::Source),
                    Action::Read(ReadAction::Copy),
                ],
                "source / copy part to clipboard",
            ),
        ],
    ),
    (
        "Mailboxes",
        &[
            (Context::List, &[Action::General(General::Search)], "search"),
            (
                Context::List,
                &[Action::General(General::SearchEverywhere)],
                "search every mailbox",
            ),
            (
                Context::List,
                &[Action::General(General::SaveView)],
                "save search as a view",
            ),
            (
                Context::List,
                &[Action::General(General::Refresh)],
                "refresh",
            ),
            (
                Context::Sidebar,
                &[
                    Action::Mailbox(MailboxAction::Create),
                    Action::Mailbox(MailboxAction::Rename),
                    Action::Mailbox(MailboxAction::Delete),
                ],
                "new / rename / delete",
            ),
            (
                Context::List,
                &[
                    Action::General(General::Accounts),
                    Action::General(General::Theme),
                ],
                "switch account / theme",
            ),
            (Context::List, &[Action::General(General::Quit)], "quit"),
        ],
    ),
];

/// Every command the palette offers, by name; its key comes from the bindings.
const COMMANDS: &[(Action, &str)] = &[
    (Action::Compose(ComposeAction::New), "Compose a message"),
    (Action::Compose(ComposeAction::Reply), "Reply to the sender"),
    (Action::Compose(ComposeAction::QuickReply), "Quick reply"),
    (
        Action::Compose(ComposeAction::ReplyAll),
        "Reply to everyone",
    ),
    (Action::Compose(ComposeAction::Forward), "Forward"),
    (Action::Compose(ComposeAction::EditDraft), "Edit this draft"),
    (
        Action::Compose(ComposeAction::Scheduled),
        "Messages waiting to be sent",
    ),
    (Action::Triage(Triage::Archive), "Archive"),
    (Action::Triage(Triage::Delete), "Delete"),
    (Action::Triage(Triage::Spam), "Spam or not spam"),
    (Action::Triage(Triage::Later), "Hide until later"),
    (
        Action::Triage(Triage::Mute),
        "Mute or unmute the conversation",
    ),
    (Action::Triage(Triage::MakeRule), "Make a rule from this"),
    (Action::Triage(Triage::RunRules), "Run the rules here"),
    (Action::Triage(Triage::MoveTo), "Move to a mailbox"),
    (Action::Triage(Triage::Label), "Add or remove a label"),
    (Action::Triage(Triage::CopyTo), "Copy to a mailbox"),
    (Action::Triage(Triage::ToggleSeen), "Mark read or unread"),
    (Action::Triage(Triage::MarkRead), "Mark read"),
    (Action::Triage(Triage::MarkUnread), "Mark unread"),
    (Action::Triage(Triage::ToggleFlag), "Flag or unflag"),
    (Action::List(ListAction::ToggleMark), "Mark this message"),
    (Action::List(ListAction::MarkAll), "Mark every message"),
    (Action::Read(ReadAction::Links), "Open a link"),
    (
        Action::Read(ReadAction::OpenAttachments),
        "Open attachments",
    ),
    (
        Action::Read(ReadAction::SaveAttachments),
        "Save attachments",
    ),
    (Action::Read(ReadAction::Browser), "Open in the browser"),
    (Action::Read(ReadAction::Images), "Load images from the web"),
    (Action::Read(ReadAction::Source), "Show the message source"),
    (Action::Read(ReadAction::Copy), "Copy part of this message"),
    (Action::Read(ReadAction::Find), "Find in this message"),
    (
        Action::Read(ReadAction::Conversation),
        "Show the whole conversation",
    ),
    (Action::Read(ReadAction::Drawer), "Conversation at the side"),
    (
        Action::Read(ReadAction::Scroll(Movement::Down)),
        "Scroll the message down",
    ),
    (
        Action::Read(ReadAction::Scroll(Movement::Up)),
        "Scroll the message up",
    ),
    (
        Action::Read(ReadAction::Scroll(Movement::PageDown)),
        "Page the message down",
    ),
    (
        Action::Read(ReadAction::Scroll(Movement::PageUp)),
        "Page the message up",
    ),
    (Action::General(General::Search), "Search this mailbox"),
    (Action::General(General::Refresh), "Refresh"),
    (Action::General(General::ToggleThreads), "Group by thread"),
    (
        Action::General(General::ToggleCompact),
        "One line per message",
    ),
    (Action::General(General::Undo), "Undo"),
    (Action::General(General::Redo), "Redo"),
    (
        Action::General(General::ToggleBundles),
        "Bundle notifications",
    ),
    (
        Action::General(General::ToggleFold),
        "Unfold or fold this bundle",
    ),
    (
        Action::General(General::ToggleLayout),
        "Reader below or beside",
    ),
    (
        Action::General(General::ToggleZoom),
        "This pane alone, or all",
    ),
    (
        Action::General(General::ToggleSidebar),
        "Hide or keep the sidebar",
    ),
    (
        Action::General(General::ToggleWidth),
        "Reading width or whole pane",
    ),
    (
        Action::General(General::ToggleSubjects),
        "Tidy or full subjects",
    ),
    (
        Action::General(General::ToggleFocus),
        "One message at a time",
    ),
    (
        Action::General(General::SearchEverywhere),
        "Search every mailbox",
    ),
    (
        Action::General(General::SaveView),
        "Save this search as a view",
    ),
    (
        Action::List(ListAction::MarkSimilar),
        "Mark messages like this",
    ),
    (
        Action::Read(ReadAction::Suggested),
        "Copy code or open page",
    ),
    (Action::Read(ReadAction::Suggested), "Answer an invitation"),
    (Action::Read(ReadAction::Unsubscribe), "Unsubscribe"),
    (Action::Mailbox(MailboxAction::Create), "New mailbox"),
    (
        Action::Mailbox(MailboxAction::Rename),
        "Rename this mailbox",
    ),
    (
        Action::Mailbox(MailboxAction::Delete),
        "Delete this mailbox",
    ),
    (Action::General(General::Theme), "Pick a theme"),
    (Action::General(General::Accounts), "Switch account"),
    (Action::General(General::Help), "Show every key"),
    (Action::General(General::Quit), "Quit"),
];

/// Follows `style`, and binds the user's own `keys` over it, each to the command it names, in place
/// of any bound before. Nothing changes when one of them can't be read.
pub fn customize(style: KeyStyle, keys: &BTreeMap<String, Keys>) -> Result<()> {
    let mut custom = Vec::new();
    for (command, keys) in keys {
        let named = |(_, name): &&(Action, &str)| name.to_lowercase().replace(' ', "-") == *command;
        let Some(&(action, _)) = COMMANDS.iter().find(named) else {
            bail!("no command is called {command:?}; `:` lists them, write dashes for spaces");
        };
        for name in keys.names() {
            let key = Key::parse(name).with_context(|| format!("the key for {command}"))?;
            custom.push((key, action));
        }
    }
    CUSTOM.set(custom);
    STYLE.set(style);
    Ok(())
}

/// The palette's choices: each command with its key, where it has one outside its own pane.
pub fn commands() -> Vec<(String, Action)> {
    let key = |action: Action| {
        [Context::List, Context::Sidebar]
            .iter()
            .find_map(|context| context.first_key(action))
            .map_or_default(Key::label)
    };
    COMMANDS
        .iter()
        .map(|&(action, name)| (format!("{name:<34}{:>8}", key(action)), action))
        .collect()
}

impl Context {
    /// The tables consulted in this context, first match winning.
    fn tables(self) -> &'static [&'static [Binding]] {
        match STYLE.get() {
            KeyStyle::Nitidus => self.own_tables(),
            KeyStyle::Fastmail => self.fastmail_tables(),
        }
    }

    /// The tables with Fastmail's keys over nitidus's own.
    fn fastmail_tables(self) -> &'static [&'static [Binding]] {
        use fastmail::{GLOBAL as F_GLOBAL, LIST as F_LIST, MESSAGE as F_MESSAGE};
        const READING: &[Binding] = fastmail::READER;
        match self {
            Self::Sidebar => &[SIDEBAR, NAVIGATION, F_GLOBAL, GLOBAL],
            Self::List | Self::Marked => &[
                F_LIST, F_MESSAGE, LIST, MESSAGE, NAVIGATION, F_GLOBAL, GLOBAL,
            ],
            Self::Reader => &[
                READING, F_MESSAGE, READER, MESSAGE, NAVIGATION, F_GLOBAL, GLOBAL,
            ],
            Self::OneByOne => &[
                READING, F_MESSAGE, READER, MESSAGE, SCROLL, F_GLOBAL, GLOBAL,
            ],
            Self::Draft => &[DRAFT],
        }
    }

    /// The tables of nitidus's own keys.
    fn own_tables(self) -> &'static [&'static [Binding]] {
        match self {
            Self::Sidebar => &[SIDEBAR, NAVIGATION, GLOBAL],
            Self::List | Self::Marked => &[LIST, MESSAGE, NAVIGATION, GLOBAL],
            Self::Reader => &[READER, MESSAGE, NAVIGATION, GLOBAL],
            Self::OneByOne => &[READER, MESSAGE, SCROLL, GLOBAL],
            Self::Draft => &[DRAFT],
        }
    }

    /// The action `event` stands for here.
    pub fn action(self, event: KeyEvent) -> Option<Action> {
        let pressed = Key::of(event);
        if let Some(action) = self
            .custom()
            .find_map(|(key, action)| (key == pressed).then_some(action))
        {
            return Some(action);
        }
        self.bound(pressed)
    }

    /// The action the tables give `key` here.
    fn bound(self, key: Key) -> Option<Action> {
        let mut bindings = self.tables().iter().flat_map(|table| table.iter());
        bindings
            .find(|binding| binding.keys.contains(&key))
            .map(|binding| binding.action)
    }

    /// The status-bar hints here.
    pub fn hints(self) -> Vec<(String, &'static str)> {
        let hints = match self {
            Self::Sidebar => SIDEBAR_HINTS,
            Self::List => LIST_HINTS,
            Self::Marked => MARKED_HINTS,
            Self::Reader => READER_HINTS,
            Self::OneByOne => ONE_BY_ONE_HINTS,
            Self::Draft => DRAFT_HINTS,
        };
        hints
            .iter()
            .map(|&(actions, text)| (self.keys_for(actions, "/"), text))
            .collect()
    }

    /// The first key of each of `actions` here, joined by `separator`.
    fn keys_for(self, actions: &[Action], separator: &str) -> String {
        let label = |action: &Action| self.key_label(*action);
        actions.iter().map(label).join(separator)
    }

    /// The key to show for `action` here, blank when it has none.
    pub fn key_label(self, action: Action) -> String {
        self.first_key(action).map_or_default(Key::label)
    }

    /// The first key that performs `action` here, leaving out any that another table or the user
    /// gives to something else.
    fn first_key(self, action: Action) -> Option<Key> {
        let mine = |(key, bound)| (bound == action).then_some(key);
        if let Some(key) = self.custom().find_map(mine) {
            return Some(key);
        }
        let bindings = self.tables().iter().flat_map(|table| table.iter());
        let mut keys = bindings
            .filter(|binding| binding.action == action)
            .flat_map(|binding| binding.keys.iter().copied());
        keys.find(|key| {
            let free = self.custom().all(|(taken, _)| taken != *key);
            free && self.bound(*key) == Some(action)
        })
    }

    /// The user's own keys here. The draft screen keeps to its own.
    fn custom(self) -> impl Iterator<Item = (Key, Action)> {
        let custom = CUSTOM.with_borrow(Clone::clone);
        custom.into_iter().filter(move |_| self != Self::Draft)
    }
}

/// The help sheet, keys read from the bindings.
pub fn help() -> Vec<HelpSection> {
    let line = |&(context, actions, text): &(Context, &[Action], &'static str)| {
        (context.keys_for(actions, " "), text)
    };
    HELP.iter()
        .map(|&(title, lines)| HelpSection {
            title,
            lines: lines.iter().map(line).collect(),
        })
        .collect()
}

impl Key {
    /// The key `event` names; Shift is ignored, as it is already in a letter's case.
    fn of(event: KeyEvent) -> Self {
        Self {
            code: event.code,
            ctrl: event.modifiers.contains(KeyModifiers::CONTROL),
        }
    }

    /// The key `name` stands for, written as hints and help write it.
    fn parse(name: &str) -> Result<Self> {
        let (ctrl, bare) = name
            .strip_prefix("ctrl-")
            .map_or((false, name), |bare| (true, bare));
        let mut chars = bare.chars();
        let code = match (bare, chars.next(), chars.next()) {
            ("space", ..) => KeyCode::Char(' '),
            ("enter", ..) => KeyCode::Enter,
            ("tab", ..) => KeyCode::Tab,
            ("backspace", ..) => KeyCode::Backspace,
            (_, Some(c), None) => KeyCode::Char(c),
            _ => bail!("{name:?} is not a key; write x, X, ctrl-x, space, enter, tab or backspace"),
        };
        Ok(Self { code, ctrl })
    }

    /// The key as hints and help write it.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "other keys are named by crossterm's own display"
    )]
    fn label(self) -> String {
        let name = match self.code {
            KeyCode::Char(' ') => "space".to_owned(),
            KeyCode::Char(c) => c.to_string(),
            KeyCode::Enter => "enter".to_owned(),
            KeyCode::Esc => "esc".to_owned(),
            KeyCode::Tab => "tab".to_owned(),
            KeyCode::BackTab => "shift-tab".to_owned(),
            other => format!("{other}").to_lowercase(),
        };
        if self.ctrl {
            format!("ctrl-{name}")
        } else {
            name
        }
    }
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    /// Binds `keys` from TOML text.
    fn customized(keys: &str) -> Result<()> {
        customize(
            KeyStyle::Nitidus,
            &toml::from_str(keys).expect("a table of keys"),
        )
    }

    #[test]
    fn the_users_key_wins_and_hints_show_it() {
        customized("archive = \"e\"\nquit = [\"ctrl-q\", \"Q\"]").expect("keys");

        let pressed = Context::List.action(KeyEvent::from(KeyCode::Char('e')));

        assert_eq!(pressed, Some(Action::Triage(Triage::Archive)));
        let keys = |action| Context::List.keys_for(&[action], "");
        assert_eq!(keys(Action::Triage(Triage::Archive)), "e");
        assert_eq!(keys(Action::General(General::Quit)), "ctrl-q");
        assert_eq!(keys(Action::Compose(ComposeAction::EditDraft)), "");
    }

    #[rstest]
    #[case::command("not-a-command = \"e\"", "no command is called")]
    #[case::key("archive = \"hyper-e\"", "the key for archive")]
    fn a_mistake_in_the_keys_is_named(#[case] keys: &str, #[case] said: &str) {
        let error = customized(keys).expect_err("a refusal");

        assert!(format!("{error:#}").contains(said), "{error:#}");
    }

    #[test]
    fn every_command_has_a_name_of_its_own() {
        assert!(COMMANDS.iter().map(|(_, name)| name).all_unique());
    }

    #[test]
    fn a_pane_key_wins_over_a_shared_one() {
        let n = KeyEvent::from(KeyCode::Char('n'));

        assert_eq!(
            Context::Sidebar.action(n),
            Some(Action::Mailbox(MailboxAction::Create))
        );
        assert_eq!(
            Context::Reader.action(n),
            Some(Action::List(ListAction::NextMessage))
        );
        assert_eq!(
            Context::Draft.action(KeyEvent::from(KeyCode::Char('q'))),
            Some(Action::Draft(DraftAction::Discard))
        );
    }

    #[test]
    fn hints_show_the_first_key_of_each_action() {
        let hints = Context::List.hints();

        assert_eq!(hints[0], ("j/k".to_owned(), "move"));
    }

    #[rstest]
    #[case::shifted_letter(
        KeyEvent::new(KeyCode::Char('R'), KeyModifiers::SHIFT),
        Context::List,
        Some(Action::Compose(ComposeAction::ReplyAll))
    )]
    #[case::control(
        KeyEvent::new(KeyCode::Char('r'), KeyModifiers::CONTROL),
        Context::Reader,
        Some(Action::General(General::Refresh))
    )]
    #[case::the_message_scrolls_from_the_list(
        KeyEvent::from(KeyCode::Char('J')),
        Context::List,
        Some(Action::Read(ReadAction::Scroll(Movement::Down)))
    )]
    #[case::plain_is_not_control(KeyEvent::from(KeyCode::Char('r')), Context::Sidebar, None)]
    #[case::global_in_a_pane(
        KeyEvent::from(KeyCode::Char('?')),
        Context::Sidebar,
        Some(Action::General(General::Help))
    )]
    #[case::draft_ignores_globals(KeyEvent::from(KeyCode::Char('?')), Context::Draft, None)]
    fn keys_map_to_actions_by_context(
        #[case] key: KeyEvent,
        #[case] context: Context,
        #[case] action: Option<Action>,
    ) {
        assert_eq!(context.action(key), action);
    }

    #[test]
    fn no_key_is_bound_twice_in_one_table() {
        let own = [GLOBAL, NAVIGATION, SIDEBAR, LIST, READER, MESSAGE, DRAFT];
        let theirs = [
            fastmail::GLOBAL,
            fastmail::LIST,
            fastmail::READER,
            fastmail::MESSAGE,
        ];
        let tables = own.into_iter().chain(theirs);
        let mut repeats = Vec::new();
        for table in tables {
            let keys: Vec<Key> = table
                .iter()
                .flat_map(|binding| binding.keys.iter().copied())
                .collect();
            repeats.extend(
                keys.iter()
                    .enumerate()
                    .filter(|(index, key)| keys[..*index].contains(key))
                    .map(|(_, key)| key.label()),
            );
        }

        assert_eq!(repeats, Vec::<String>::new());
    }

    #[test]
    fn every_command_in_the_palette_shows_a_key() {
        let keyless: Vec<String> = commands()
            .into_iter()
            .map(|(label, _)| label)
            .filter(|label| label.ends_with(' '))
            .collect();

        assert_eq!(keyless, Vec::<String>::new());
    }

    #[rstest]
    #[case::archive('y', Context::List, Action::Triage(Triage::Archive))]
    #[case::reply_all('a', Context::Reader, Action::Compose(ComposeAction::ReplyAll))]
    #[case::undo('z', Context::List, Action::General(General::Undo))]
    #[case::refresh('u', Context::List, Action::General(General::Refresh))]
    #[case::back_to_the_list('u', Context::Reader, Action::Focus(FocusMove::Left))]
    #[case::next_message('j', Context::Reader, Action::List(ListAction::NextMessage))]
    #[case::next_row('j', Context::List, Action::Move(Movement::Down))]
    #[case::nitidus_keys_remain('E', Context::List, Action::Read(ReadAction::Conversation))]
    fn fastmails_keys_go_over_the_defaults(
        #[case] key: char,
        #[case] context: Context,
        #[case] action: Action,
    ) {
        customize(KeyStyle::Fastmail, &BTreeMap::new()).expect("keys");

        assert_eq!(
            context.action(KeyEvent::from(KeyCode::Char(key))),
            Some(action)
        );
    }

    #[test]
    fn hints_never_show_a_key_fastmails_keys_took() {
        customize(KeyStyle::Fastmail, &BTreeMap::new()).expect("keys");

        let scroll = Context::Reader.hints().swap_remove(0);
        let nameless: Vec<String> = commands()
            .into_iter()
            .map(|(label, _)| label)
            .filter(|label| label.ends_with(' '))
            .collect();

        assert_eq!(scroll, ("J/K".to_owned(), "scroll"));
        assert_eq!(nameless, Vec::<String>::new());
    }

    #[test]
    fn the_help_sheet_reads_its_keys_from_the_bindings() {
        let help: Vec<String> = help()
            .iter()
            .flat_map(|section| {
                section
                    .lines
                    .iter()
                    .map(|(keys, text)| format!("{keys:>10}  {text}"))
            })
            .collect();

        insta::assert_snapshot!(help.join("\n"));
    }
}
