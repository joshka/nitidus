//! One list over every mailbox: what the copies hold at once, then what the backend finds in each
//! mailbox in turn. Junk and trash are left out.
//!
//! A search says it is for all of them (`in:all`), so it can be typed, kept as a view and put in
//! the settings like any other. Rows there carry their mailbox in their id; everything that acts on
//! rows asks here which messages they are.

use std::collections::VecDeque;

use itertools::Itertools as _;

use super::App;
use super::connection::Connection;
use super::triage::plural;
use crate::mail::{Envelope, EnvelopePage, MessageRef, PageQuery, Selection};
use crate::model::{Extent, Query, row_id, row_parts};
use crate::ui::envelope_list::Loading;
use crate::worker::{Listing, ListingPurpose};

/// How far a search of every mailbox has got. One listing is asked for at a time.
#[derive(Debug, Default)]
pub struct Scan {
    /// The listing being waited for.
    waiting: Option<PageQuery>,

    /// Those to ask for after it.
    next: VecDeque<PageQuery>,

    /// Those past `sync.limit`, asked for when the list is read to its end.
    beyond: VecDeque<PageQuery>,

    /// Whether a mailbox couldn't be searched.
    failed: bool,
}

/// Which messages are marked.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Marking {
    /// Those picked.
    #[default]
    ByHand,

    /// Everything the search finds, as it arrives.
    EveryResult,
}

impl Scan {
    /// Whether there is more to ask for.
    pub fn is_part(&self) -> bool {
        self.waiting.is_some() || !self.next.is_empty() || !self.beyond.is_empty()
    }
}

impl App {
    /// Whether the list is drawn from every mailbox.
    pub(super) fn is_everywhere(&self) -> bool {
        self.search.as_ref().is_some_and(Query::is_everywhere)
    }

    /// The message a row's id names.
    pub(super) fn place_of(&self, row: &str) -> MessageRef {
        let (mailbox, id) = row_parts(row).map_or_else(
            || (self.mailbox(), row.to_owned()),
            |(mailbox, id)| (mailbox.to_owned(), id.to_owned()),
        );
        MessageRef { mailbox, id }
    }

    /// The mailbox the selected message is in, or the open one.
    pub(super) fn current_mailbox(&self) -> String {
        let current = self.list.current();
        current.map_or_else(|| self.mailbox(), |row| self.place_of(&row.id).mailbox)
    }

    /// The messages `rows` name, by mailbox.
    pub(super) fn selections_of(&self, rows: &[String]) -> Vec<Selection> {
        let messages = rows.iter().map(|row| self.place_of(row));
        let by_mailbox = messages.into_group_map_by(|message| message.mailbox.clone());
        let selections = by_mailbox.into_iter().map(|(mailbox, messages)| Selection {
            mailbox,
            ids: messages.into_iter().map(|message| message.id).collect(),
        });
        selections
            .sorted_by(|a, b| a.mailbox.cmp(&b.mailbox))
            .collect()
    }

    /// The ids of the rows showing `selection`, none when the list doesn't show its mailbox.
    pub(super) fn rows_of(&self, selection: &Selection) -> Vec<String> {
        if self.is_everywhere() {
            let ids = selection.ids.iter();
            ids.map(|id| row_id(&selection.mailbox, id)).collect()
        } else if selection.mailbox == self.mailbox() {
            selection.ids.clone()
        } else {
            Vec::new()
        }
    }

    /// Whether the list shows messages of `mailbox`.
    pub(super) fn shows(&self, mailbox: &str) -> bool {
        self.is_everywhere() || mailbox == self.mailbox()
    }

    /// Every message the search finds in the copies at hand and in what the backend answered.
    pub(super) fn found_everywhere(&self, query: &Query, open: Option<&str>) -> Vec<Envelope> {
        self.boxes.everywhere(&self.worth_keeping(), query, open)
    }

    /// Asks the backend about every mailbox whose copy can't answer the search.
    pub(super) fn search_everywhere(&mut self, query: &Query) {
        self.scan = Scan::default();
        let asked = query.asked();
        if !asked.is_empty() && !query.is_ours() {
            let beyond = self.worth_keeping().into_iter();
            let beyond = beyond
                .filter(|mailbox| !(query.is_local() && self.boxes.is_complete(mailbox)))
                .map(|mailbox| PageQuery {
                    search: Some(asked.to_owned()),
                    ..PageQuery::whole(mailbox)
                });
            self.scan.next = beyond.collect();
        }
        self.scan_on();
    }

    /// Goes on past `sync.limit` in the mailboxes that hold more than that.
    pub(super) fn scan_the_rest(&mut self) {
        if self.scan.waiting.is_none() {
            self.scan.next.append(&mut self.scan.beyond);
            self.scan_on();
        }
    }

    /// Asks for the next listing of the scan, or ends it.
    fn scan_on(&mut self) {
        self.scan.waiting = self.scan.next.pop_front();
        let Some(query) = self.scan.waiting.clone() else {
            self.list.loading = Loading::Idle;
            return;
        };
        self.list.loading = Loading::More;
        self.ask_for(query, ListingPurpose::Scan);
    }

    /// One mailbox answered, with its first or a later page. An answer to a search that has been
    /// left since is dropped.
    pub(super) fn scanned(&mut self, listing: &Listing, page: EnvelopePage) {
        let query = &listing.query;
        if self.scan.waiting.as_ref() != Some(query) {
            return;
        }
        if page.next_page.is_some() {
            let next = query.at_page(query.page + 1);
            if query.page * query.size < self.settings.sync.limit
                || self.marking == Marking::EveryResult
            {
                self.scan.next.push_front(next);
            } else {
                self.scan.beyond.push_back(next);
            }
        }
        self.boxes
            .show_found_in(&query.mailbox, query.page, page.envelopes);
        self.scan_on();
        self.show_list();
    }

    /// One mailbox couldn't be searched: go on with the next, unless the connection is gone.
    pub(super) fn scan_failed(&mut self, listing: &Listing) {
        if self.scan.waiting.as_ref() != Some(&listing.query) {
            return;
        }
        self.scan.failed = true;
        if self.connection == Connection::Down {
            self.scan.next.clear();
        }
        self.scan_on();
        self.show_list();
    }

    /// Marks every message listed, or clears the marks when all are marked. What a search still has
    /// to load is marked as it arrives.
    pub(super) fn mark_all(&mut self) {
        if self.list.len() == 0 && !self.has_more_to_find() {
            self.info("Nothing to mark");
            return;
        }
        let had_marks = self.list.has_marks();
        self.list.toggle_mark_all();
        self.marking = Marking::ByHand;
        let cleared = had_marks && !self.list.has_marks();
        if self.search.is_some() && !cleared {
            self.marking = Marking::EveryResult;
            self.keep_marking();
        } else if self.list.has_marks() && self.list.extent == Extent::Part {
            let count = self.list.targets().len();
            self.info(format!("Marked the {count} listed; there are more below"));
        }
    }

    /// Marks what has arrived, and loads the next page of the search if there is one.
    pub(super) fn keep_marking(&mut self) {
        if self.marking == Marking::ByHand {
            return;
        }
        self.list.mark_all();
        let count = self.list.targets().len();
        if self.has_more_to_find() {
            self.info(format!("Marked {count}, loading more · esc stops"));
            self.find_more();
        } else {
            self.marking = Marking::ByHand;
            let missed = if self.scan.failed {
                "; some mailboxes couldn't be searched"
            } else {
                ""
            };
            self.info(format!("Marked {count} message{}{missed}", plural(count)));
        }
    }

    /// Whether the backend has found more for the search than is listed.
    pub(super) fn has_more_to_find(&self) -> bool {
        self.list.loading == Loading::More || self.found_next.is_some() || self.scan.is_part()
    }

    /// A page of the search couldn't be loaded: what is marked is not all of it.
    pub(super) fn stop_marking(&mut self) {
        if std::mem::take(&mut self.marking) == Marking::EveryResult {
            let count = self.list.targets().len();
            self.error(format!("Marked {count}; the rest couldn't be loaded"));
        }
    }

    /// Forgets what the backend found, and what was still to be asked of it.
    pub(super) fn leave_search(&mut self) {
        self.boxes.close_search();
        self.found_next = None;
        self.scan = Scan::default();
        self.marking = Marking::ByHand;
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::Path;

    use super::super::tests::{app, press, settle};
    use super::*;
    use crate::mail::Role;

    /// Searches for `text` and waits for every answer.
    fn search(app: &mut App, text: &str) {
        app.search_for(text.to_owned());
        settle(app);
    }

    /// The mailboxes the listed messages are in, sorted.
    fn places(app: &mut App) -> Vec<String> {
        app.list.mark_all();
        let selections = app.selections_of(&app.list.targets()).into_iter();
        let places = selections.map(|selection| selection.mailbox).collect();
        app.list.clear_marks();
        places
    }

    /// The id of the mailbox that plays `role`.
    fn id_of(app: &App, role: Role) -> String {
        app.sidebar.find(role).expect("the mailbox").id.clone()
    }

    /// How many messages the mailbox called `name` holds.
    fn count_in(app: &mut App, name: &str) -> usize {
        app.sidebar.select_named(name);
        app.open_mailbox();
        settle(app);
        app.list.len()
    }

    /// Delivers `count` messages about zebras to the inbox under `dir`.
    fn deliver(dir: &Path, count: usize) {
        let inbox = walk(dir).expect("the inbox");
        for number in 0..count {
            let message = format!(
                "From: Zoe <zoe@example.org>\r\nSubject: Herd {number}\r\n\
                 Message-ID: <z{number}@x>\r\nDate: Mon, 1 Jun 2020 10:00:00 +0000\r\n\r\n\
                 A zebra.\r\n"
            );
            fs::write(inbox.join(format!("{number}.zebra:2,S")), message).expect("a message");
        }
    }

    /// The first `cur` folder of an inbox under `dir`.
    fn walk(dir: &Path) -> Option<std::path::PathBuf> {
        let entries = fs::read_dir(dir).ok()?.flatten().map(|entry| entry.path());
        let mut folders: Vec<_> = entries.filter(|path| path.is_dir()).collect();
        folders.sort();
        let here = folders.iter().find(|path| path.ends_with("cur")).cloned();
        here.or_else(|| folders.iter().find_map(|path| walk(path)))
    }

    #[test]
    fn every_mailbox_is_listed_but_junk_and_trash() {
        let (_dir, mut app) = app();

        search(&mut app, "in:all");

        let places = places(&mut app);
        let left_out = [id_of(&app, Role::Junk), id_of(&app, Role::Trash)];
        assert!(places.len() > 2, "{places:?}");
        assert!(left_out.iter().all(|mailbox| !places.contains(mailbox)));
    }

    #[test]
    fn a_result_opens_from_its_own_mailbox() {
        let (_dir, mut app) = app();
        let archive = id_of(&app, Role::Archive);
        search(&mut app, "in:all");
        let rows = app.list.envelopes_among(&app.list.targets());
        assert_eq!(rows.len(), 1);

        while app.current_mailbox() != archive {
            press(&mut app, "j");
        }

        let open = app.current_message().expect("a message");
        assert_eq!(open.mailbox, archive);
        assert!(!open.id.contains('\u{1f}'));
        press(&mut app, "HH");
        let still_needs_reading = app.reader.toggle_source();
        assert!(!still_needs_reading, "the source arrived");
    }

    #[test]
    fn archiving_every_result_is_one_step_to_undo() {
        let (_dir, mut app) = app();
        search(&mut app, "in:all is:read");
        let before = places(&mut app);

        press(&mut app, "V");
        app.triage(crate::app::action::Triage::Archive);
        let archived = places(&mut app);
        press(&mut app, "u");

        assert!(before.len() > 1);
        assert_ne!(archived, before);
        assert_eq!(places(&mut app), before);
    }

    #[test]
    fn marking_every_result_loads_and_marks_the_rest() {
        let (dir, mut app) = app();
        deliver(dir.path(), 60);

        app.search_for("body:zebra".to_owned());
        app.mark_all();
        settle(&mut app);

        assert_eq!(app.list.targets().len(), 60);

        app.triage(crate::app::action::Triage::Archive);
        app.send_waiting();
        settle(&mut app);
        assert!(count_in(&mut app, "Archive") >= 60);
    }

    #[test]
    fn leaving_the_search_forgets_what_it_still_asked_for() {
        let (_dir, mut app) = app();
        app.search_for("in:all body:the".to_owned());

        app.search_for(String::new());
        settle(&mut app);

        assert!(!app.is_everywhere() && !app.scan.is_part());
        assert_eq!(app.list.loading, Loading::Idle);
        assert_eq!(app.current_mailbox(), app.mailbox());
    }
}
