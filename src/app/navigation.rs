//! Moving around: focus between panes, selections within them, opening mailboxes and messages,
//! and paging through a mailbox.

use super::App;
use super::action::{Action, FocusMove, General, ListAction};
use super::everywhere::Marking;
use super::keymap::Context;
use super::overlay::{Overlay, PromptFor};
use crate::mail::{MessageRef, Role};
use crate::model::{EVERYWHERE, Query};
use crate::settings::SidebarPlace;
use crate::ui::envelope_list::{Keep, Subjects};
use crate::ui::layout::PaneFocus;
use crate::ui::movement::{Movement, Navigate};
use crate::ui::overlay::{Picker, Prompt};
use crate::ui::reader::Measure;
use crate::ui::sidebar::View;

/// The search prompt's hint: the pimdir query language, by example.
const SEARCH_HINT: &str = "from:ada  subject:engine  is:unread  has:attachment  date:2d";

/// The pane keys go to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Focus {
    /// The mailbox list.
    Sidebar,

    /// The envelope list.
    List,

    /// The message reader.
    Reader,
}

/// Which panes are drawn, where the terminal has room for all of them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Shown {
    /// Every pane.
    #[default]
    All,

    /// The focused one alone, following the focus.
    Focused,
}

impl Focus {
    /// The pane `movement` leads to from this one.
    fn moved(self, movement: FocusMove) -> Self {
        match (movement, self) {
            (FocusMove::Next | FocusMove::Right, Self::Sidebar)
            | (FocusMove::Previous | FocusMove::Left, Self::Reader) => Self::List,
            (FocusMove::Next | FocusMove::Right, Self::List)
            | (FocusMove::Previous, Self::Sidebar)
            | (FocusMove::Right, Self::Reader) => Self::Reader,
            (FocusMove::Next, Self::Reader)
            | (FocusMove::Previous | FocusMove::Left, Self::List)
            | (FocusMove::Left, Self::Sidebar) => Self::Sidebar,
        }
    }
}

/// How much of the search shown has been typed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Typed {
    /// All of it.
    Entered,

    /// What there is of it so far.
    SoFar,
}

impl App {
    /// Where keys are read now.
    pub(super) fn context(&self) -> Context {
        match (self.drafting.is_open(), self.focus) {
            (true, _) => Context::Draft,
            (false, _) if self.one_by_one.is_some() => Context::OneByOne,
            (false, Focus::Sidebar) => Context::Sidebar,
            (false, Focus::List) if self.list.has_marks() => Context::Marked,
            (false, Focus::List) => Context::List,
            (false, Focus::Reader) => Context::Reader,
        }
    }

    /// Moves focus between panes.
    pub(super) fn move_focus(&mut self, movement: FocusMove) {
        self.set_focus(self.focus.moved(movement));
    }

    /// Focuses `focus`, telling the sidebar and list whether they have it.
    pub(super) fn set_focus(&mut self, focus: Focus) {
        let pane = |pane: Focus| {
            if focus == pane {
                PaneFocus::Focused
            } else {
                PaneFocus::Unfocused
            }
        };
        self.focus = focus;
        self.sidebar.focus = pane(Focus::Sidebar);
        self.list.focus = pane(Focus::List);
    }

    /// Moves the focused pane's selection or scroll, opening what becomes selected.
    pub(super) fn move_focused(&mut self, movement: Movement) {
        if self.drafting.navigate(movement) {
            return;
        }
        match self.focus {
            Focus::Sidebar if self.sidebar.navigate(movement) => self.open_mailbox(),
            Focus::List if self.list.navigate(movement) => self.open_current(),
            Focus::Reader => drop(self.reader.navigate(movement)),
            Focus::Sidebar | Focus::List => {}
        }
    }

    /// Actions on the envelope list.
    pub(super) fn list_action(&mut self, action: ListAction) {
        match action {
            ListAction::Open => self.open_in_reader(),
            ListAction::ToggleMark => self.mark_and_advance(),
            ListAction::MarkAll => self.mark_all(),
            ListAction::MarkSimilar => self.pick_similar(),
            ListAction::NextMessage => self.step_message(Movement::Down),
            ListAction::PreviousMessage => self.step_message(Movement::Up),
        }
    }

    /// The open mailbox's id.
    pub(super) fn mailbox(&self) -> String {
        self.sidebar
            .current()
            .map_or_else(|| "INBOX".into(), |mailbox| mailbox.id.clone())
    }

    /// Whether the mailbox acted on, the open one or the selected message's, plays `role`.
    pub(super) fn in_role(&self, role: Role) -> bool {
        let open = self.current_mailbox();
        let mut mailboxes = self.sidebar.mailboxes().iter();
        mailboxes.any(|mailbox| mailbox.id == open && mailbox.role() == role)
    }

    /// The selected message.
    pub(super) fn current_message(&self) -> Option<MessageRef> {
        Some(self.place_of(&self.list.current()?.id))
    }

    /// Opens the sidebar's selected mailbox or view: what is kept of it at once, then what is new.
    pub(super) fn open_mailbox(&mut self) {
        let query = self.sidebar.view().map(|view| view.query.clone());
        self.open_list(query);
    }

    /// Lists the open mailbox, narrowed to what `search` finds when given.
    fn open_list(&mut self, mut search: Option<Query>) {
        self.look_up(search.as_mut());
        let mailbox = self.mailbox();
        let title = self.title_of(search.as_ref());
        let text = search.as_ref().map(|query| query.text().to_owned());
        self.search = search;
        self.typed = Typed::Entered;
        self.leave_search();
        self.load_everywhere();
        self.close_message();
        self.list.open(title, text);
        self.opened = Some(mailbox);
        self.untouched = true;
        self.check_open_mailbox();
        self.show_list_keeping(Keep::Top);
        self.search_backend();
    }

    /// What to call the list of the open mailbox or view, or of every mailbox for `search`.
    fn title_of(&self, search: Option<&Query>) -> String {
        match (self.sidebar.view(), self.sidebar.current()) {
            (Some(view), _) => view.name.clone(),
            (None, _) if search.is_some_and(Query::is_everywhere) => "All mailboxes".to_owned(),
            (None, Some(open)) => open.label().to_owned(),
            (None, None) => self.mailbox(),
        }
    }

    /// Loads the copy of every mailbox when the search is for them all, and names them for the
    /// list.
    fn load_everywhere(&mut self) {
        if !self.is_everywhere() {
            return;
        }
        for mailbox in self.worth_keeping() {
            self.boxes.load(&mailbox);
        }
        let labels = self.sidebar.mailboxes().iter();
        self.list.places = labels
            .map(|mailbox| (mailbox.id.clone(), mailbox.label().to_owned()))
            .collect();
    }

    /// Opens the selected message and focuses the reader.
    fn open_in_reader(&mut self) {
        self.open_current();
        self.set_focus(Focus::Reader);
    }

    /// Marks the selected message and moves to the next.
    fn mark_and_advance(&mut self) {
        self.list.toggle_mark();
        if std::mem::take(&mut self.marking) == Marking::EveryResult {
            self.info("Marking by hand; what is still loading stays unmarked");
        }
        self.move_focused(Movement::Down);
    }

    /// Asks which messages like the selected one to mark.
    fn pick_similar(&mut self) {
        let groups = self.list.similar();
        if groups.is_empty() {
            self.info("Nothing else here is like this message");
            return;
        }
        let items = groups
            .into_iter()
            .map(|group| (format!("{:>3}  {}", group.ids.len(), group.name), group.ids))
            .collect();
        self.overlay = Some(Overlay::Similar(Picker::new(
            "Mark messages like this",
            items,
        )));
    }

    /// Reads the next or previous message without leaving the reader.
    fn step_message(&mut self, movement: Movement) {
        if self.list.navigate(movement) {
            self.open_current();
        }
    }

    /// Switches between the date and thread views.
    pub(super) fn toggle_threads(&mut self) {
        let threaded = self.list.toggle_threads();
        self.info(if threaded { "Thread view" } else { "Date view" });
    }

    /// Switches between two-line and one-line rows.
    pub(super) fn toggle_compact(&mut self) {
        let compact = self.list.toggle_compact();
        self.info(if compact {
            "Compact rows"
        } else {
            "Comfortable rows"
        });
    }

    /// Switches between the reader beside the list and below it.
    pub(super) fn toggle_layout(&mut self) {
        self.stacked = !self.stacked;
        self.info(if self.stacked {
            "Reader below the list"
        } else {
            "Reader beside the list"
        });
    }

    /// Wraps messages to the reading width, or to the whole pane, as wide tables like.
    pub(super) fn toggle_width(&mut self) {
        let (measure, said) = match self.measure {
            Measure::Set => (Measure::Pane, "Messages as wide as the pane"),
            Measure::Pane => (Measure::Set, "Messages at reading width"),
        };
        self.measure = measure;
        self.info(said);
    }

    /// Keeps the sidebar in view, or only while it has the keys.
    pub(super) fn toggle_sidebar(&mut self) {
        let (place, said) = match self.sidebar_place {
            SidebarPlace::Shown => (SidebarPlace::WhenUsed, "Sidebar hidden until you go to it"),
            SidebarPlace::WhenUsed => (SidebarPlace::Shown, "Sidebar always there"),
        };
        self.sidebar_place = place;
        if place == SidebarPlace::WhenUsed && self.focus == Focus::Sidebar {
            self.set_focus(Focus::List);
        }
        self.info(said);
    }

    /// Shows the focused pane alone, or every pane again.
    pub(super) fn toggle_zoom(&mut self) {
        let (shown, said) = match self.shown {
            Shown::All => (Shown::Focused, "This pane alone · esc for all"),
            Shown::Focused => (Shown::All, "Every pane"),
        };
        self.shown = shown;
        self.info(said);
    }

    /// Switches between tidied subjects and subjects as sent.
    pub(super) fn toggle_subjects(&mut self) {
        let said = match self.list.toggle_subjects() {
            Subjects::AsSent => "Subjects as sent",
            Subjects::Tidy => "Tidy subjects",
        };
        self.info(said);
    }

    /// Starts or stops going through the mailbox one message at a time.
    pub(super) fn toggle_one_by_one(&mut self) {
        let start = self.one_by_one.is_none();
        self.one_by_one = start.then(|| self.list.len());
        self.set_focus(if start { Focus::Reader } else { Focus::List });
    }

    /// Switches bundles on or off.
    pub(super) fn toggle_bundles(&mut self) {
        let bundled = self.list.toggle_bundles();
        let unfold = Context::List.key_label(Action::General(General::ToggleFold));
        self.info(if bundled {
            format!("Bundled · {unfold} unfolds one")
        } else {
            "Every message on its own row".to_owned()
        });
        self.open_current();
    }

    /// Unfolds the selected bundle, or folds it again.
    pub(super) fn toggle_fold(&mut self) {
        if self.list.toggle_fold() {
            self.open_current();
        } else {
            self.info("Not in a bundle");
        }
    }

    /// Steps back: closes the source, shows every pane, leaves the reader, clears marks, then
    /// clears the search.
    pub(super) fn back(&mut self) {
        if self.reader.showing_source() {
            self.reader.toggle_source();
        } else if self.reader.finding().is_some() {
            self.reader.find("");
        } else if self.one_by_one.is_some() {
            self.toggle_one_by_one();
        } else if self.shown == Shown::Focused {
            self.toggle_zoom();
        } else if self.focus == Focus::Reader {
            self.set_focus(Focus::List);
        } else if self.list.has_marks() {
            self.marking = Marking::ByHand;
            self.list.clear_marks();
        } else if self.search.take().is_some() {
            self.sidebar.close_view();
            self.open_mailbox();
        }
    }

    /// Asks what to call the active search as a view.
    pub(super) fn prompt_save_view(&mut self) {
        let Some(search) = self.search.clone() else {
            self.error("Search first (/), then save it as a view");
            return;
        };
        let title = format!("Save “{}” as a view", search.text());
        let prompt = Prompt::new(title, "", "Name of the view");
        self.overlay = Some(Overlay::Prompt(prompt, PromptFor::SaveView));
    }

    /// Saves the active search as the view `name` and opens it.
    pub(super) fn save_view(&mut self, name: &str) {
        if let Some(search) = self.search.clone().filter(|_| !name.is_empty()) {
            self.sidebar.add_view(View::new(name.to_owned(), search));
            self.recount();
            self.open_mailbox();
        }
    }

    /// Asks what to search for, starting from the active search.
    pub(super) fn prompt_search(&mut self) {
        let active = self.search.as_ref().map_or_default(Query::text);
        // Nothing but the scope: leave the cursor where the search goes.
        let gap = if active == EVERYWHERE { " " } else { "" };
        self.prompt_search_from(format!("{active}{gap}"));
    }

    /// Asks what to search every mailbox for, starting from the active search.
    pub(super) fn prompt_search_everywhere(&mut self) {
        let active = self.search.as_ref().map_or_default(Query::asked);
        let text = format!("{EVERYWHERE} {active}");
        self.preview_search(&text);
        self.prompt_search_from(text);
    }

    /// Asks what to search for, starting from `text`.
    fn prompt_search_from(&mut self, text: String) {
        let prompt = Prompt::new("Search", text, SEARCH_HINT);
        self.overlay = Some(Overlay::Prompt(
            prompt,
            PromptFor::Search(self.search.clone()),
        ));
    }

    /// Narrows the list to what `text` finds so far in the copy at hand. Half a search that can't
    /// be read leaves the list as it is. One about what messages say goes by senders, subjects and
    /// the messages kept here until it is entered and the backend answers it.
    pub(super) fn preview_search(&mut self, text: &str) {
        let mut query = if text.is_empty() {
            None
        } else {
            match Query::parse(text) {
                Ok(query) => Some(query),
                Err(_) => return,
            }
        };
        self.look_up(query.as_mut());
        self.typed = Typed::SoFar;
        self.leave_search();
        self.list.title = self.title_of(query.as_ref());
        self.list.search = query.as_ref().map(|query| query.text().to_owned());
        self.search = query;
        self.load_everywhere();
        self.show_list_keeping(Keep::Top);
    }

    /// Finds what `query` looks for in the messages kept here.
    fn look_up(&mut self, query: Option<&mut Query>) {
        if let Some(query) = query {
            let looked = query.look_up(&self.boxes.store);
            self.boxes.settle(looked);
        }
    }

    /// Goes back to the search shown `before` one was typed.
    pub(super) fn end_preview(&mut self, before: Option<Query>) {
        if self.typed == Typed::SoFar {
            self.open_list(before);
        }
    }

    /// Searches the open mailbox for `query`, or lists it plainly when blank.
    pub(super) fn search_for(&mut self, query: String) {
        if query.is_empty() {
            self.open_list(None);
            return;
        }
        match Query::parse(&query) {
            Ok(query) => self.open_list(Some(query)),
            Err(error) => {
                self.error(error);
                self.prompt_search_from(query);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;
    use ratatui::crossterm::event::{KeyCode, KeyEvent};
    use rstest::rstest;

    use super::super::tests::{app, press};
    use super::*;

    #[test]
    fn a_search_narrows_the_list_as_it_is_typed_and_esc_puts_it_back() {
        let (_dir, mut app) = app();
        let all = app.list.len();
        press(&mut app, "j/ada");
        let narrowed = app.list.len();
        let everyone = app.list.current().map(|first| first.sender().to_owned());

        app.on_key(KeyEvent::from(KeyCode::Esc));

        assert_eq!(everyone.as_deref(), Some("Ada Lovelace"));
        assert!(narrowed < all, "{narrowed} of {all}");
        assert_eq!((app.list.len(), app.search.is_none()), (all, true));
    }

    #[test]
    fn a_message_wraps_to_the_settings_or_to_the_pane() {
        let (_dir, mut app) = app();
        let mut terminal = Terminal::new(TestBackend::new(120, 30)).expect("a test terminal");
        app.settings.read.width = 60;
        let mut widest = |app: &mut App| {
            terminal.draw(|frame| app.render(frame)).expect("a frame");
            app.reader.widest
        };

        let set = widest(&mut app);
        press(&mut app, "=");

        assert_eq!((set, widest(&mut app)), (Some(60), None));
    }

    #[test]
    fn a_hidden_sidebar_is_there_only_while_it_has_the_keys() {
        let (_dir, mut app) = app();
        let mut terminal = Terminal::new(TestBackend::new(120, 30)).expect("a test terminal");
        let mut width = |app: &mut App| {
            terminal.draw(|frame| app.render(frame)).expect("a frame");
            app.panes.sidebar.width
        };

        press(&mut app, "|");
        let hidden = width(&mut app);
        press(&mut app, "h");
        let used = width(&mut app);
        press(&mut app, "l");

        assert_eq!((hidden, used, width(&mut app)), (0, 22, 0));
    }

    #[test]
    fn a_zoomed_pane_follows_the_focus_until_esc() {
        let (_dir, mut app) = app();
        let drawn = |app: &mut App| {
            let mut terminal = Terminal::new(TestBackend::new(120, 30)).expect("a test terminal");
            terminal.draw(|frame| app.render(frame)).expect("a frame");
            let panes = app.panes;
            [panes.sidebar, panes.list, panes.reader].map(|pane| pane.width)
        };

        press(&mut app, "Z");
        let list = drawn(&mut app);
        app.on_key(KeyEvent::from(KeyCode::Enter));
        let reader = drawn(&mut app);
        app.on_key(KeyEvent::from(KeyCode::Esc));
        let all = drawn(&mut app);

        assert_eq!((list, reader), ([0, 120, 0], [0, 0, 120]));
        assert_eq!((app.focus, all.contains(&0)), (Focus::Reader, false));
    }

    #[test]
    fn results_passing_by_are_not_marked_read() {
        let (_dir, mut app) = app();
        let unread = app.list.unread();

        press(&mut app, "/is:unread");
        app.housekeeping();

        assert_eq!(app.list.unread(), unread);
    }

    #[rstest]
    #[case(FocusMove::Next, Focus::Sidebar, Focus::List)]
    #[case(FocusMove::Next, Focus::List, Focus::Reader)]
    #[case(FocusMove::Next, Focus::Reader, Focus::Sidebar)]
    #[case(FocusMove::Previous, Focus::Sidebar, Focus::Reader)]
    #[case(FocusMove::Previous, Focus::List, Focus::Sidebar)]
    #[case(FocusMove::Previous, Focus::Reader, Focus::List)]
    #[case(FocusMove::Left, Focus::Sidebar, Focus::Sidebar)]
    #[case(FocusMove::Left, Focus::List, Focus::Sidebar)]
    #[case(FocusMove::Left, Focus::Reader, Focus::List)]
    #[case(FocusMove::Right, Focus::Sidebar, Focus::List)]
    #[case(FocusMove::Right, Focus::List, Focus::Reader)]
    #[case(FocusMove::Right, Focus::Reader, Focus::Reader)]
    fn focus_moves_between_the_three_panes(
        #[case] movement: FocusMove,
        #[case] from: Focus,
        #[case] to: Focus,
    ) {
        assert_eq!(from.moved(movement), to);
    }
}
