//! Keeping the copies of mailboxes up to date: a first page often, a whole listing when the copy is
//! known to be missing something, and a search on the backend when envelopes can't answer it.

use std::time::Instant;

use super::triage::plural;
use super::{App, Awaiting};
use crate::mail::{Envelope, EnvelopePage, Mailbox, PageQuery, Role, Selection};
use crate::model::{Extent, Query};
use crate::ui::envelope_list::{Keep, Loading};
use crate::worker::{Failure, Lane, Listing, ListingPurpose, Request, Ticket};

impl App {
    /// Lists the open mailbox's first page: at once when nothing is shown yet, else quietly.
    pub(super) fn check_open_mailbox(&mut self) {
        self.last_check = Some(Instant::now());
        let mailbox = self.mailbox();
        let purpose = if self.boxes.load(&mailbox) {
            ListingPurpose::Check
        } else {
            ListingPurpose::Open
        };
        self.ask_for(PageQuery::first(mailbox, None), purpose);
    }

    /// Checks for new mail once enough time has passed, unless the last check is still running.
    pub(super) fn check_when_due(&mut self) {
        let every = self.settings.sync.check_every();
        let busy = self
            .pending
            .iter()
            .any(|pending| pending.lane == Lane::Background);
        if busy || self.last_check.is_some_and(|last| last.elapsed() < every) {
            return;
        }
        if self.opened.is_none() {
            self.last_check = Some(Instant::now());
            if self.open_default_account() {
                return;
            }
            self.request("Loading mailboxes", Request::Mailboxes);
            return;
        }
        self.check_open_mailbox();
        let inbox = self.sidebar.find(Role::Inbox).map(|inbox| inbox.id.clone());
        if let Some(inbox) = inbox.filter(|inbox| *inbox != self.mailbox()) {
            self.check_mailbox(inbox);
        }
        if self.last_count.elapsed() >= super::COUNT_EVERY {
            self.count_mailboxes();
        }
    }

    /// Checks another mailbox something was moved to, if there is a copy of it to keep right.
    pub(super) fn check_mailbox(&mut self, mailbox: String) {
        if self.boxes.load(&mailbox) {
            self.ask_for(PageQuery::first(mailbox, None), ListingPurpose::Check);
        }
    }

    /// Lists the whole open mailbox again, and searches again.
    pub(super) fn refresh(&mut self) {
        self.check_open_mailbox();
        self.list_all(self.mailbox());
        self.search_backend();
        self.count_mailboxes();
        self.list_calendars();
    }

    /// Lists the whole of `mailbox` in the background, unless that is under way.
    fn list_all(&mut self, mailbox: String) {
        if self.boxes.start_pass(&mailbox) {
            self.ask_for(PageQuery::whole(mailbox), ListingPurpose::Pass);
        }
    }

    /// Asks the backend to search the open mailbox, when envelopes alone can't answer.
    pub(super) fn search_backend(&mut self) {
        if let Some(query) = self.search.clone().filter(Query::is_everywhere) {
            self.search_everywhere(&query);
            return;
        }
        let mailbox = self.mailbox();
        let complete = self.boxes.is_complete(&mailbox);
        let beyond = self
            .search
            .as_ref()
            .filter(|query| !query.is_ours() && (!query.is_local() || !complete));
        if let Some(query) = beyond {
            let query = PageQuery::first(mailbox, Some(query.asked().to_owned()));
            self.list.loading = Loading::More;
            self.ask_for(query, ListingPurpose::Search);
        }
    }

    /// Lists the next page of what the backend found, when the selection nears the end.
    pub(super) fn find_more_if_near_end(&mut self) {
        if self.list.near_end() {
            self.find_more();
        }
    }

    /// Lists the next page of what the backend found, unless one is on its way.
    pub(super) fn find_more(&mut self) {
        if self.is_everywhere() {
            self.scan_the_rest();
            return;
        }
        let idle = self.list.loading == Loading::Idle && self.boxes.shows_found();
        let Some(page) = self.found_next.filter(|_| idle) else {
            return;
        };
        let search = self.search.as_ref().map(|query| query.asked().to_owned());
        self.list.loading = Loading::More;
        let query = PageQuery::first(self.mailbox(), search).at_page(page);
        self.ask_for(query, ListingPurpose::Search);
    }

    /// Sends a listing, remembered so a failure can be put right.
    pub(super) fn ask_for(&mut self, query: PageQuery, purpose: ListingPurpose) {
        let doing = if matches!(purpose, ListingPurpose::Search | ListingPurpose::Scan) {
            "Searching"
        } else {
            "Loading messages"
        };
        let listing = Listing { query, purpose };
        let ticket = self.track(doing, Request::Envelopes(listing.clone()));
        self.awaiting.insert(ticket, Awaiting::Listing(listing));
    }

    /// A page arrived.
    pub(super) fn listed(&mut self, asked: Ticket, listing: &Listing, page: EnvelopePage) {
        match listing.purpose {
            ListingPurpose::Open | ListingPurpose::Check => self.first_page(asked, listing, page),
            ListingPurpose::Pass => self.pass_page(asked, listing, page),
            ListingPurpose::Search => self.found_page(listing, page),
            ListingPurpose::Scan => self.scanned(listing, page),
            ListingPurpose::Stock => self.looked_at(asked, listing, page),
        }
    }

    /// A first page: say what arrived, and list the rest when the copy is missing some.
    fn first_page(&mut self, asked: Ticket, listing: &Listing, page: EnvelopePage) {
        let mailbox = &listing.query.mailbox;
        let known = self.boxes.load(mailbox);
        let news = self
            .boxes
            .first_page(mailbox, asked, page, self.settings.sync.limit);
        self.meet(mailbox, &news.arrived);
        self.stock_arrivals(&news.arrived);
        if news.incomplete {
            self.list_all(mailbox.clone());
        }
        let untouched = std::mem::take(&mut self.untouched) && self.list.at_top();
        if self.shows(mailbox) {
            self.show_list_keeping(if untouched { Keep::Top } else { Keep::Place });
        } else {
            self.recount();
        }
        let arrived = self.select_returned(mailbox, news.arrived);
        if known && self.is_inbox(mailbox) {
            if !untouched {
                self.count_arrivals(arrived.len());
            }
            self.announce(mailbox, &arrived);
            self.file_arrivals(mailbox, &arrived);
        }
        self.gather_conversation();
    }

    /// Says how many new messages arrived, if any did.
    fn count_arrivals(&mut self, count: usize) {
        if count > 0 {
            self.info(format!("{count} new message{}", plural(count)));
        }
    }

    /// The newest messages of a mailbox to be read offline. What it lacks beyond them is listed
    /// when the mailbox is opened.
    fn looked_at(&mut self, asked: Ticket, listing: &Listing, page: EnvelopePage) {
        let (mailbox, limit) = (&listing.query.mailbox, self.settings.sync.limit);
        let news = self.boxes.first_page(mailbox, asked, page, limit);
        self.meet(mailbox, &news.arrived);
        self.take_up(mailbox);
    }

    /// Selects the first of `arrived` that an undo was bringing back, answering those that are
    /// really new.
    fn select_returned(&mut self, mailbox: &str, arrived: Vec<Envelope>) -> Vec<Envelope> {
        let (returned, new): (Vec<_>, Vec<_>) = arrived
            .into_iter()
            .partition(|envelope| self.outbox.came_back(envelope));
        let ids = returned.first().map(|envelope| envelope.id.clone());
        let rows = self.rows_of(&Selection {
            mailbox: mailbox.to_owned(),
            ids: ids.into_iter().collect(),
        });
        if let Some(row) = rows.first() {
            self.list.select(row);
            self.open_current();
        }
        new
    }

    /// A page of a whole listing: ask for the next, unless that was the last.
    fn pass_page(&mut self, asked: Ticket, listing: &Listing, page: EnvelopePage) {
        let mailbox = &listing.query.mailbox;
        let limit = self.settings.sync.limit;
        let was_whole = self.boxes.is_complete(mailbox);
        let (news, goes_on) = self.boxes.pass_page(mailbox, asked, page, limit);
        self.meet(mailbox, &news.arrived);
        if was_whole && self.is_inbox(mailbox) {
            self.file_arrivals(mailbox, &news.arrived);
        }
        if goes_on {
            let next = listing.query.at_page(listing.query.page + 1);
            self.ask_for(next, ListingPurpose::Pass);
        }
        let settled = |query: &Query| query.is_local() && !query.is_everywhere();
        if self.search.as_ref().is_none_or(settled) && self.boxes.is_complete(&self.mailbox()) {
            self.boxes.close_search();
            self.found_next = None;
        }
        if news.due {
            self.take_up(mailbox);
        }
    }

    /// Shows what the copy of `mailbox` now holds, in the list or only in the counts.
    fn take_up(&mut self, mailbox: &str) {
        if self.shows(mailbox) {
            self.show_list();
        } else {
            self.recount();
        }
    }

    /// Search results, dropped when another search or mailbox was opened meanwhile.
    fn found_page(&mut self, listing: &Listing, page: EnvelopePage) {
        let search = self.search.as_ref().map(|query| query.asked().to_owned());
        let shown = PageQuery::first(self.mailbox(), search);
        if !listing.query.same_listing(&shown) || self.is_everywhere() {
            return;
        }
        self.found_next = page.next_page.is_some().then_some(listing.query.page + 1);
        self.boxes.show_found(listing.query.page, page.envelopes);
        self.list.loading = Loading::Idle;
        self.show_list();
    }

    /// A listing failed: the connection is down, or the mailbox is gone.
    pub(super) fn listing_failed(&mut self, listing: &Listing) {
        self.list.loading = Loading::Idle;
        match listing.purpose {
            ListingPurpose::Pass => {
                self.boxes.abandon_pass(&listing.query.mailbox);
                self.take_up(&listing.query.mailbox);
            }
            ListingPurpose::Open | ListingPurpose::Check => self.disconnected(),
            ListingPurpose::Scan => self.scan_failed(listing),
            ListingPurpose::Search => self.stop_marking(),
            ListingPurpose::Stock => {}
        }
    }

    /// Has the empty list say why nothing is in it, when what failed was to fill it.
    /// Answers whether it does.
    pub(super) fn explain_empty_list(
        &mut self,
        settles: Option<&Awaiting>,
        failure: &Failure,
    ) -> bool {
        let filling = match settles {
            Some(Awaiting::Listing(listing)) => self.opens_on(listing),
            _ => failure.action == "list mailboxes" && self.opened.is_none(),
        };
        if filling {
            self.list.trouble = Some(failure.error.clone());
        }
        filling
    }

    /// Whether `listing` was to show the open mailbox, of which there is no copy yet.
    fn opens_on(&mut self, listing: &Listing) -> bool {
        let mailbox = &listing.query.mailbox;
        let first = matches!(
            listing.purpose,
            ListingPurpose::Open | ListingPurpose::Check
        );
        first && *mailbox == self.mailbox() && !self.boxes.load(mailbox)
    }

    /// Shows the open mailbox or search as it stands, keeping the selection where it is.
    pub(super) fn show_list(&mut self) {
        self.show_list_keeping(Keep::Place);
    }

    /// Shows the open mailbox as it stands, once one is open.
    pub(super) fn show_list_if_open(&mut self) {
        if self.opened.is_some() {
            self.show_list();
        }
    }

    /// Shows the open mailbox or search as it stands.
    pub(super) fn show_list_keeping(&mut self, keep: Keep) {
        let mailbox = self.mailbox();
        let current = self.list.current().filter(|_| matches!(keep, Keep::Place));
        let open = current.map(|envelope| envelope.id.as_str());
        let envelopes = match self.search.as_ref().filter(|query| query.is_everywhere()) {
            Some(query) => self.found_everywhere(query, open),
            None => self.boxes.visible(&mailbox, self.search.as_ref(), open),
        };
        let known = self.boxes.load(&mailbox);
        self.list.extent = self.extent(&mailbox);
        if known {
            self.list.trouble = None;
        }
        if known && self.list.loading == Loading::FirstPage {
            self.list.loading = Loading::Idle;
        }
        self.list.show(envelopes, keep);
        self.keep_marking();
        self.recount();
        self.open_current();
    }

    /// Whether the list holds all it stands for.
    fn extent(&self, mailbox: &str) -> Extent {
        let whole = if self.is_everywhere() {
            !self.scan.is_part()
        } else if self.boxes.shows_found() {
            self.found_next.is_none()
        } else {
            self.boxes.is_complete(mailbox)
        };
        if whole { Extent::Whole } else { Extent::Part }
    }

    /// Counts the sidebar's views and mailboxes from their copies, and names the labels they show.
    pub(super) fn recount(&mut self) {
        let labels = self.label_names();
        self.list.labels = self.boxes.labels(&labels, &self.list.message_ids());
        if let Some(inbox) = self.sidebar.find(Role::Inbox).map(|inbox| inbox.id.clone()) {
            let queries = self.sidebar.view_queries();
            if let Some(counts) = self.boxes.counts(&inbox, &queries) {
                self.sidebar.set_view_counts(&counts);
            }
        }
        let unread: Vec<(String, usize)> = self
            .sidebar
            .mailboxes()
            .iter()
            .filter_map(|mailbox| Some((mailbox.id.clone(), self.boxes.unread(&mailbox.id)?)))
            .collect();
        for (mailbox, unread) in unread {
            self.sidebar.set_unread(mailbox, unread);
        }
    }

    /// Asks the backend how many unread messages each mailbox has.
    pub(super) fn count_mailboxes(&mut self) {
        self.last_count = Instant::now();
        self.request("Counting", Request::Counts);
    }

    /// Counts arrived. A mailbox the backend doesn't count is listed instead, which only a local
    /// backend declines.
    pub(super) fn mailboxes_counted(&mut self, mailboxes: Vec<Mailbox>) {
        for mailbox in mailboxes {
            match mailbox.unread {
                Some(unread) => self.sidebar.set_unread(mailbox.id, unread),
                None if !self.boxes.load(&mailbox.id) => self.list_all(mailbox.id),
                None => {}
            }
        }
        self.recount();
    }

    /// The mailboxes arrived: keep them for next time, show them, count them, and finish what an
    /// earlier run left undone.
    pub(super) fn mailboxes_listed(&mut self, mailboxes: Vec<Mailbox>) {
        let kept = self.boxes.store.keep_mailboxes(&mailboxes);
        self.boxes.settle(kept);
        self.show_mailboxes(mailboxes);
        self.count_mailboxes();
        self.request("Loading mailboxes", Request::Masks);
        self.request("Reading contacts", Request::Contacts);
        self.gather_answers();
        self.restock();
        self.take_on_left_over();
    }

    /// Lists the sent messages, and loads the archive kept from before: with the inbox, these hold
    /// the other halves of conversations.
    fn gather_answers(&mut self) {
        if let Some(sent) = self.sidebar.find(Role::Sent).map(|sent| sent.id.clone()) {
            self.boxes.load(&sent);
            self.ask_for(PageQuery::first(sent, None), ListingPurpose::Check);
        }
        if let Some(archive) = self.sidebar.find(Role::Archive) {
            self.boxes.load(&archive.id.clone());
        }
        self.gather_conversation();
    }

    /// Shows `mailboxes`, opening the one asked for on the command line, else keeping the open one.
    pub(super) fn show_mailboxes(&mut self, mailboxes: Vec<Mailbox>) {
        self.sidebar.set_mailboxes(mailboxes);
        if let Some(name) = self.initial_mailbox.take() {
            self.sidebar.select_named(&name);
        }
        if self.opened.as_ref() != Some(&self.mailbox()) {
            self.open_mailbox();
        }
    }

    /// Whether `mailbox` is the inbox.
    fn is_inbox(&self, mailbox: &str) -> bool {
        self.sidebar
            .find(Role::Inbox)
            .is_some_and(|inbox| inbox.id == mailbox)
    }
}
