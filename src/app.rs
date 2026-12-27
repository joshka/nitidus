//! The app: screen state, the event loop, and the step from a key to a worker request.
//!
//! A key becomes an [`Action`](action::Action) through the [`keymap`], or goes to the open overlay.
//! Each action group is performed by the module that owns it: [`navigation`], [`triage`],
//! [`compose`], [`reading`] and [`mailboxes`]. Worker answers come back through [`responses`], and
//! [`view`] draws the components.

mod action;
mod arrivals;
mod calendar;
mod compose;
mod connection;
mod contacts;
mod copying;
mod drawer;
mod elsewhere;
mod everywhere;
mod finder;
mod go;
mod invitations;
mod keymap;
mod labels;
mod mailboxes;
mod masked;
mod mouse;
mod mute;
mod navigation;
mod notice;
mod opening;
mod outbox;
mod overlay;
mod perform;
mod pictures;
mod quick_reply;
mod reading;
mod recipients;
mod reload;
mod responses;
mod rules;
mod senders;
mod snooze;
mod stock;
mod sync;
mod tasks;
mod themes;
mod triage;
mod view;
mod when;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use anyhow::Result;
use ratatui::DefaultTerminal;
use ratatui::crossterm::event::{self, Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use ratatui_image::picker::Picker;

use self::arrivals::Attention;
use self::calendar::Planner;
use self::compose::Drafting;
use self::connection::Connection;
use self::everywhere::{Marking, Scan};
pub use self::keymap::customize as use_keys;
use self::masked::Masks;
use self::mouse::Panes;
use self::navigation::{Focus, Shown, Typed};
use self::notice::Notice;
use self::opening::Opening;
use self::outbox::Outbox;
use self::overlay::Overlay;
use self::stock::Stock;
use crate::mail::{Accounts, Contact, MessageRef};
use crate::model::{Boxes, Query};
use crate::settings::{ReaderPlace, Settings, SidebarPlace, Watch};
use crate::store::Store;
use crate::terminal;
use crate::ui::envelope_list::EnvelopeList;
use crate::ui::reader::{Measure, Reader};
use crate::ui::sidebar::{Sidebar, View};
use crate::worker::{AccountSpec, BringBack, Lane, Listing, Request, Ticket, Worker};

/// How long the loop waits for a key before drawing again, which also turns the spinner.
const FRAME: Duration = Duration::from_millis(80);

/// How long quitting waits for writes to finish.
const QUIT_TIMEOUT: Duration = Duration::from_secs(10);

/// How often every mailbox's unread messages are counted, which costs a server more than a check.
const COUNT_EVERY: Duration = Duration::from_secs(300);

/// What stands for the account's name while none could be opened. Nothing is kept under it.
const NO_ACCOUNT: &str = "no account";

/// The app.
pub struct App {
    /// The settings.
    settings: Settings,

    /// Where the accounts are written, kept to open another one.
    accounts: Accounts,

    /// The open account, `None` while the config can't say which is the default.
    account: Option<String>,

    /// Where the local copy of the mail is kept, for the same reason.
    database: Option<PathBuf>,

    /// The account's mailboxes: the local copy with the user's changes over it.
    boxes: Boxes,

    /// Moves, deletes and sends on their way out, and what undo takes back.
    outbox: Outbox,

    /// Where opening the selected message has got.
    opening: Opening,

    /// What is still to be fetched for reading offline.
    stock: Stock,

    /// What the answers to some requests settle, by ticket.
    awaiting: HashMap<Ticket, Awaiting>,

    /// The last ticket given out.
    latest: Ticket,

    /// The worker running mail commands.
    worker: Worker,

    /// Whether the backend answers.
    connection: Connection,

    /// The mailbox list.
    sidebar: Sidebar,

    /// The envelope list.
    list: EnvelopeList,

    /// The message reader.
    reader: Reader,

    /// How the terminal draws images, once it was asked.
    graphics: Option<Picker>,

    /// The draft being written, if any, which takes over the main area.
    drafting: Drafting,

    /// Whether the reader sits below the list rather than beside it.
    stacked: bool,

    /// How wide a message's text may be.
    measure: Measure,

    /// When the sidebar is there.
    sidebar_place: SidebarPlace,

    /// Which panes are drawn.
    shown: Shown,

    /// How many messages there were when going through them one at a time began, if it has.
    one_by_one: Option<usize>,

    /// Which pane keys go to.
    focus: Focus,

    /// The floating panel taking keys, if any.
    overlay: Option<Overlay>,

    /// What the worker is doing, newest last, as the top bar shows it.
    pending: Vec<Pending>,

    /// A message for the status bar, until it expires.
    notice: Option<Notice>,

    /// The active search of the open mailbox.
    search: Option<Query>,

    /// What a search of every mailbox still asks for.
    scan: Scan,

    /// Whether the search shown was entered, or is still being typed.
    typed: Typed,

    /// Whether what a search still finds is marked as it arrives.
    marking: Marking,

    /// The next page of what the backend found for the search, if there is more.
    found_next: Option<usize>,

    /// The mailbox shown, `None` before the first is opened.
    opened: Option<String>,

    /// Whether the list has just been opened, so newer mail may still move the selection up.
    untouched: bool,

    /// The mailbox to open once mailboxes are listed, from `--mailbox`.
    initial_mailbox: Option<String>,

    /// When the open mailbox was last listed or checked; `None` when it is due at once.
    last_check: Option<Instant>,

    /// When the mailboxes were last counted.
    last_count: Instant,

    /// When the other accounts were last looked at for mail to send.
    last_clear: Option<Instant>,

    /// Where the panes are, for the mouse.
    panes: Panes,

    /// Whether the user is looking, as far as the terminal says.
    attention: Attention,

    /// The address book, as last read.
    contacts: Vec<Contact>,

    /// The calendars.
    planner: Planner,

    /// Whether the account has masked addresses.
    masks: Masks,

    /// Notices changes to the settings file.
    watch: Watch,

    /// Frames drawn, which turn the spinner.
    tick: usize,

    /// Whether the loop should end.
    quit: bool,
}

/// What an answer settles.
enum Awaiting {
    /// The errand with this number.
    Errand(i64),

    /// The errand with this number, a draft the server is asked to hold.
    Hold(i64),

    /// What the server holds.
    HeldMail,

    /// The draft of a message the server held.
    TakenBack,

    /// Messages an undo is moving back.
    BringBack(BringBack),

    /// Which labels these messages have.
    Labels(Vec<String>),

    /// The draft of a reply typed under its message.
    QuickReply,

    /// The draft of a message to this address.
    LetterTo(String),

    /// A message to show.
    Read(MessageRef),

    /// A message fetched ahead.
    Ahead(MessageRef),

    /// A listing.
    Listing(Listing),
}

/// A request not answered yet.
struct Pending {
    /// Its ticket.
    ticket: Ticket,

    /// What the top bar says while it runs.
    doing: &'static str,

    /// The lane it runs on.
    lane: Lane,
}

impl App {
    /// An app on `account`, opening `mailbox` first when given. It shows what was kept from the
    /// last run at once, and asks for the mailboxes.
    #[expect(clippy::too_many_lines, reason = "one line per field")]
    pub fn new(account: &AccountSpec, settings: Settings, mailbox: Option<String>) -> Self {
        let name = account.account.as_deref().unwrap_or(NO_ACCOUNT).to_owned();
        let database = account.account.as_ref().and(account.database.as_deref());
        let (mut boxes, trouble) = open_boxes(database, &name);
        let contacts = boxes.store.contacts();
        let contacts = boxes.settle(contacts).unwrap_or_default();
        let views = settings.views.as_ref();
        let mut app = Self {
            accounts: account.accounts.clone(),
            account: account.account.clone(),
            database: account.database.clone(),
            boxes,
            outbox: Outbox::default(),
            opening: Opening::default(),
            stock: Stock::default(),
            awaiting: HashMap::new(),
            latest: Ticket::default(),
            worker: Worker::spawn(account),
            connection: Connection::default(),
            sidebar: Sidebar::new(
                name,
                views.map_or_else(View::standard, |views| View::all(views)),
            ),
            list: EnvelopeList::loading("Inbox".into()),
            reader: Reader::default(),
            graphics: None,
            drafting: Drafting::default(),
            stacked: settings.list.reader == ReaderPlace::Below,
            measure: Measure::default(),
            sidebar_place: settings.list.sidebar,
            shown: Shown::default(),
            one_by_one: None,
            focus: Focus::List,
            overlay: None,
            pending: Vec::new(),
            notice: trouble.map(Notice::error),
            search: None,
            scan: Scan::default(),
            typed: Typed::Entered,
            marking: Marking::ByHand,
            found_next: None,
            opened: None,
            untouched: true,
            initial_mailbox: mailbox,
            last_check: Some(Instant::now()),
            last_count: Instant::now(),
            last_clear: None,
            tick: 0,
            panes: Panes::default(),
            attention: Attention::Here,
            watch: Watch::new(&settings.path),
            contacts,
            planner: Planner::default(),
            masks: Masks::Missing,
            quit: false,
            settings,
        };
        app.start();
        app
    }

    /// Shows what is kept of the account, and asks the backend for its mailboxes.
    fn start(&mut self) {
        self.list.set_up(self.settings.list);
        self.set_focus(Focus::List);
        let kept = self.boxes.store.mailboxes();
        let kept = self.boxes.settle(kept).unwrap_or_default();
        if !kept.is_empty() {
            self.show_mailboxes(kept);
        }
        self.take_up_calendars();
        self.take_on_left_over();
        self.reopen_left_draft();
        self.request("Loading mailboxes", Request::Mailboxes);
    }

    /// Runs until the user quits: draw, take worker answers, take a key, then housekeeping. Answers
    /// what to say of changes that couldn't go out.
    pub fn run(mut self, terminal: &mut DefaultTerminal) -> Result<Option<String>> {
        self.graphics = terminal::graphics();
        self.set_up_pictures();
        terminal::listen(self.settings.mouse);
        while !self.quit {
            terminal.draw(|frame| self.render(frame))?;
            self.take_responses();
            self.take_events()?;
            if self.drafting.take_edit_request() {
                self.edit_draft(terminal)?;
            }
            self.housekeeping();
        }
        self.finish_writes();
        Ok(self.left_waiting())
    }

    /// Sends what still waits and lets the worker finish, so quitting loses nothing. What is
    /// scheduled for later stays in the journal.
    pub(super) fn finish_writes(&mut self) {
        self.send_waiting();
        let deadline = Instant::now() + QUIT_TIMEOUT;
        while self.writing() && Instant::now() < deadline {
            self.take_responses();
            self.keep_calendars();
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    /// Whether a change is still on its way to a server.
    fn writing(&self) -> bool {
        let mail = self
            .pending
            .iter()
            .any(|pending| pending.lane == Lane::Write);
        mail || self.planner.is_writing()
    }

    /// What the user is waiting for, newest first; background work goes unmentioned.
    fn doing(&self) -> Option<&'static str> {
        let mut newest = self.pending.iter().rev();
        newest
            .find(|pending| pending.lane != Lane::Background)
            .map(|pending| pending.doing)
    }

    /// Sends a request, naming it in the top bar until it is answered.
    fn request(&mut self, doing: &'static str, request: Request) {
        let _untracked = self.track(doing, request);
    }

    /// As [`Self::request`], answering the ticket the answer will carry.
    fn track(&mut self, doing: &'static str, request: Request) -> Ticket {
        let lane = request.lane();
        let ticket = self.worker.send(request);
        self.latest = ticket;
        self.pending.push(Pending {
            ticket,
            doing,
            lane,
        });
        ticket
    }

    /// Folds in every answer that has arrived.
    fn take_responses(&mut self) {
        while let Some((ticket, response)) = self.worker.try_recv() {
            self.pending.retain(|pending| pending.ticket != ticket);
            self.on_response(ticket, response);
        }
    }

    /// Waits up to a frame for something to happen, and handles all that has, up to one that needs
    /// the terminal.
    fn take_events(&mut self) -> Result<()> {
        if !event::poll(FRAME)? {
            return Ok(());
        }
        loop {
            self.on_event(&event::read()?);
            let stop = self.quit || self.drafting.wants_edit();
            if stop || !event::poll(Duration::ZERO)? {
                return Ok(());
            }
        }
    }

    /// A key press, the mouse, or word of whether the user is looking.
    fn on_event(&mut self, event: &Event) {
        match *event {
            Event::Key(key) if key.kind == KeyEventKind::Press => self.on_key(key),
            Event::Mouse(mouse) => self.on_mouse(mouse),
            Event::FocusGained => self.attention = Attention::Here,
            Event::FocusLost => self.attention = Attention::Away,
            Event::Key(_) | Event::Paste(_) | Event::Resize(..) => {}
        }
    }

    /// Ctrl-C quits anywhere; an open overlay takes the key; otherwise the keymap maps it.
    fn on_key(&mut self, key: KeyEvent) {
        self.list.follow();
        if key.code == KeyCode::Char('c') && key.modifiers.contains(KeyModifiers::CONTROL) {
            self.quit = true;
        } else if let Some(overlay) = self.overlay.take() {
            self.on_overlay_key(overlay, key);
        } else if let Some(action) = self.context().action(key) {
            self.perform(action);
        }
    }

    /// Turns the spinner, expires the notice, and does what has come due.
    fn housekeeping(&mut self) {
        self.tick = self.tick.wrapping_add(1);
        if self.notice.as_ref().is_some_and(Notice::expired) {
            self.notice = None;
        }
        self.send_due();
        self.clear_others_when_due();
        self.mark_seen_when_due();
        self.fetch_pictures_when_due();
        self.check_when_due();
        self.stock_when_idle();
        self.keep_calendars();
        self.reload_when_changed();
        self.show_woken();
        self.boxes
            .prune(self.pending.first().map(|pending| pending.ticket));
        if let Some(trouble) = self.boxes.take_trouble() {
            self.error(format!("Local copy: {trouble}"));
        }
    }

    /// Says something went well.
    fn info(&mut self, text: impl Into<String>) {
        self.notice = Some(Notice::info(text));
    }

    /// Says something failed.
    fn error(&mut self, text: impl Into<String>) {
        self.notice = Some(Notice::error(text));
    }
}

/// The mailboxes kept at `database` for `account`. Without a database that opens, they are kept in
/// memory for this run; the second value then says what went wrong.
fn open_boxes(database: Option<&Path>, account: &str) -> (Boxes, Option<String>) {
    let in_memory = || Store::in_memory(account).expect("SQLite opens a database in memory");
    match database.map(|path| Store::open(path, account)) {
        None => (Boxes::new(in_memory()), None),
        Some(Ok(store)) => (Boxes::new(store), None),
        Some(Err(error)) => {
            let trouble = format!("Nothing will be kept for next time: {error:#}");
            (Boxes::new(in_memory()), Some(trouble))
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use insta::assert_snapshot;
    use jiff::civil::date;
    use jiff::tz::TimeZone;
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;
    use tempfile::TempDir;

    use super::*;
    use crate::demo::{self, Store as DemoStore};
    use crate::ui::test_support::text;

    /// The app on a demo account dated in mid-2020, with its first mailbox and message loaded.
    pub(super) fn app() -> (TempDir, App) {
        let dir = TempDir::new().expect("a temporary directory");
        let now = date(2020, 6, 15)
            .at(12, 0, 0, 0)
            .to_zoned_datetime(TimeZone::system())
            .expect("a fixed time");
        let config = demo::create_at(dir.path(), DemoStore::Maildir, &now).expect("the demo");
        let mut app = App::new(&spec(config), settings(), None);
        settle(&mut app);
        (dir, app)
    }

    /// The demo account of the Himalaya config at `config`, its copy kept beside it.
    pub(super) fn spec(config: PathBuf) -> AccountSpec {
        AccountSpec {
            database: Some(config.with_file_name("nitidus.db")),
            accounts: Accounts::Files(vec![config]),
            account: Some("demo".into()),
        }
    }

    /// What `app` was opened on.
    pub(super) fn spec_of(app: &App) -> AccountSpec {
        AccountSpec {
            accounts: app.accounts.clone(),
            account: Some(app.sidebar.account.clone()),
            database: app.database.clone(),
        }
    }

    /// The default settings, but a message counts as read as soon as it is shown.
    pub(super) fn settings() -> Settings {
        toml::from_str("read.seen-after = 0").expect("settings")
    }

    /// Folds in answers until nothing is pending, or ten seconds pass.
    pub(super) fn settle(app: &mut App) {
        let deadline = Instant::now() + Duration::from_secs(10);
        while !app.pending.is_empty() && Instant::now() < deadline {
            app.take_responses();
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// Presses `keys` in turn, settling after each.
    pub(super) fn press(app: &mut App, keys: &str) {
        for c in keys.chars() {
            app.on_key(KeyEvent::from(KeyCode::Char(c)));
            settle(app);
        }
    }

    /// The whole screen as text.
    pub(super) fn screen(app: &mut App) -> String {
        let mut terminal = Terminal::new(TestBackend::new(120, 30)).expect("a test terminal");
        terminal.draw(|frame| app.render(frame)).expect("a frame");
        text(terminal.backend().buffer())
    }

    /// Masks the dates, which the local time zone shifts: list dates and the reader's long date.
    fn date_filters() -> Vec<(&'static str, &'static str)> {
        vec![
            (r"\b\d{4}-\d{2}-\d{2}\b", "yyyy-mm-dd"),
            (
                r"\w{3}, +\d{1,2} \w{3} \d{4}  \d{2}:\d{2}",
                "Day, d Mon yyyy  hh:mm",
            ),
        ]
    }

    #[test]
    fn it_opens_on_the_inbox_with_the_newest_message_read() {
        let (_dir, mut app) = app();

        let screen = screen(&mut app);

        insta::with_settings!({ filters => date_filters() }, { assert_snapshot!(screen); });
    }

    #[test]
    fn marking_two_and_archiving_moves_both() {
        let (_dir, mut app) = app();

        press(&mut app, "jxxa");

        let screen = screen(&mut app);
        insta::with_settings!({ filters => date_filters() }, { assert_snapshot!(screen); });
    }

    #[test]
    fn the_help_sheet_opens_over_the_list() {
        let (_dir, mut app) = app();

        press(&mut app, "?");

        let screen = screen(&mut app);
        insta::with_settings!({ filters => date_filters() }, { assert_snapshot!(screen); });
    }
}
