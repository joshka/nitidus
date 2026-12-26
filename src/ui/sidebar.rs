//! The mailbox list, a tinted column on the left with the account at its foot.

use std::collections::HashMap;

use ratatui::prelude::*;
use ratatui::widgets::Widget;

use super::layout::{Emphasis, PaneFocus, below, cells, line};
use super::movement::{Movement, Navigate};
use super::theme;
use crate::mail::{Mailbox, Role};
use crate::model::Query;
use crate::settings::ViewSetting;

/// Whether the backend answers.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Connection {
    /// It hasn't answered yet in this run.
    #[default]
    Untried,

    /// It answered last time.
    Up,

    /// It couldn't be reached last time.
    Down,
}

/// The sidebar's state.
#[derive(Default)]
pub struct Sidebar {
    /// The mailboxes, sorted by role then name.
    mailboxes: Vec<Mailbox>,

    /// The index of the open mailbox.
    selected: usize,

    /// Whether keys move the sidebar's selection.
    pub focus: PaneFocus,

    /// The account's name, shown at the foot.
    pub account: String,

    /// How many messages of each mailbox are unread, by id, once known.
    unread: HashMap<String, usize>,

    /// Whether the backend answered last time it was asked.
    pub connection: Connection,

    /// The saved searches, listed under the mailboxes and run on the inbox.
    views: Vec<View>,
}

/// A saved search.
#[derive(Clone, Debug)]
pub struct View {
    /// The name shown.
    pub name: String,

    /// The search it runs.
    pub query: Query,

    /// How many messages match, once counted.
    count: Option<usize>,
}

/// Rows above the first mailbox: a margin, the heading and a gap.
const FIRST_ROW: usize = 3;

/// Rows between the last mailbox and the first view: a gap, the heading and a gap.
const VIEWS_HEADING: usize = 3;

/// The views shown when the settings name none.
const VIEWS: [(&str, &str); 6] = [
    ("Later", "is:later"),
    ("Unread", "is:unread"),
    ("Flagged", "is:flagged"),
    ("Files", "has:attachment"),
    ("Failing CI", "subject:\"run failed\""),
    ("Last 2 days", "date:2d"),
];

impl Sidebar {
    /// A sidebar for `account` with `views`, waiting for its mailboxes.
    pub fn new(account: String, views: Vec<View>) -> Self {
        Self {
            account,
            views,
            ..Self::default()
        }
    }

    /// Replaces the mailboxes, keeping the selection on the same mailbox when it is still there.
    pub fn set_mailboxes(&mut self, mut mailboxes: Vec<Mailbox>) {
        let open = self.current().map(|mailbox| mailbox.id.clone());
        mailboxes.sort_by_key(|mailbox| (mailbox.role(), mailbox.label().to_lowercase()));
        self.mailboxes = mailboxes;
        self.selected = 0;
        match open {
            Some(id) => self.select_named(&id),
            None => self.select_role(Role::Inbox),
        }
    }

    /// The open mailbox: the selected one, or the inbox under an open view.
    pub fn current(&self) -> Option<&Mailbox> {
        self.mailboxes
            .get(self.selected)
            .or_else(|| self.find(Role::Inbox))
    }

    /// The open view, if one is selected.
    pub fn view(&self) -> Option<&View> {
        self.views
            .get(self.selected.checked_sub(self.mailboxes.len())?)
    }

    /// The views' names, in order.
    pub fn view_names(&self) -> impl Iterator<Item = &str> {
        self.views.iter().map(|view| view.name.as_str())
    }

    /// Selects the view at `index`.
    pub fn select_view(&mut self, index: usize) {
        self.selected = self.mailboxes.len() + index.min(self.views.len().saturating_sub(1));
    }

    /// Leaves an open view for the inbox it searches.
    pub fn close_view(&mut self) {
        if self.view().is_some() {
            self.select_role(Role::Inbox);
        }
    }

    /// Adds a view and selects it.
    pub fn add_view(&mut self, view: View) {
        self.views.push(view);
        self.selected = self.mailboxes.len() + self.views.len() - 1;
    }

    /// The views, which stay on the list when the account is switched.
    pub fn views(&self) -> &[View] {
        &self.views
    }

    /// The views' searches, in order.
    pub fn view_queries(&self) -> Vec<&Query> {
        self.views.iter().map(|view| &view.query).collect()
    }

    /// Takes how many messages each view matches, in order.
    pub fn set_view_counts(&mut self, counts: &[Option<usize>]) {
        for (view, &count) in self.views.iter_mut().zip(counts) {
            view.count = count;
        }
    }

    /// Takes how many messages of `mailbox` are unread.
    pub fn set_unread(&mut self, mailbox: String, unread: usize) {
        self.unread.insert(mailbox, unread);
    }

    /// What to call the mailbox with this id.
    pub fn label_of(&self, id: &str) -> String {
        let mailbox = self.mailboxes.iter().find(|mailbox| mailbox.id == id);
        mailbox.map_or(id, Mailbox::label).to_owned()
    }

    /// The id of the mailbox called `name`, whatever the case.
    pub fn id_of(&self, name: &str) -> Option<String> {
        let called = |mailbox: &&Mailbox| {
            [mailbox.label(), &mailbox.name, &mailbox.id]
                .iter()
                .any(|known| known.eq_ignore_ascii_case(name))
        };
        self.mailboxes
            .iter()
            .find(called)
            .map(|mailbox| mailbox.id.clone())
    }

    /// Replaces the views, leaving an open one for the inbox.
    pub fn set_views(&mut self, views: Vec<View>) {
        self.close_view();
        self.views = views;
    }

    /// Selects the mailbox or view drawn at `row` of the sidebar, answering whether that changed
    /// the selection.
    pub fn click(&mut self, row: u16) -> bool {
        let row = usize::from(row);
        let mailboxes = self.mailboxes.len();
        let views_top = FIRST_ROW + mailboxes + VIEWS_HEADING;
        let index = if let Some(view) = row.checked_sub(views_top) {
            (view < self.views.len()).then_some(mailboxes + view)
        } else {
            row.checked_sub(FIRST_ROW).filter(|&row| row < mailboxes)
        };
        index.is_some_and(|index| std::mem::replace(&mut self.selected, index) != index)
    }

    /// Every mailbox, in sidebar order.
    pub fn mailboxes(&self) -> &[Mailbox] {
        &self.mailboxes
    }

    /// The first mailbox playing `role`.
    pub fn find(&self, role: Role) -> Option<&Mailbox> {
        self.mailboxes.iter().find(|mailbox| mailbox.role() == role)
    }

    /// Opens the mailbox `name` names, by id or label, if there is one.
    pub fn select_named(&mut self, name: &str) {
        if let Some(index) = self
            .mailboxes
            .iter()
            .position(|mailbox| mailbox.is_named(name))
        {
            self.selected = index;
        }
    }

    /// Opens the first mailbox playing `role`, if there is one.
    fn select_role(&mut self, role: Role) {
        if let Some(index) = self
            .mailboxes
            .iter()
            .position(|mailbox| mailbox.role() == role)
        {
            self.selected = index;
        }
    }
}

impl Navigate for Sidebar {
    fn navigate(&mut self, movement: Movement) -> bool {
        let before = self.selected;
        let rows = self.mailboxes.len() + self.views.len();
        self.selected = movement.index(self.selected, rows);
        self.selected != before
    }
}

/// The glyph beside a mailbox of `role`.
fn icon(role: Role) -> &'static str {
    match role {
        Role::Inbox => "↓",
        Role::Drafts => "✎",
        Role::Sent => "↑",
        Role::Archive => "▤",
        Role::Junk => "!",
        Role::Trash => "✕",
        Role::Other => "▫",
    }
}

impl Widget for &Sidebar {
    fn render(self, area: Rect, buf: &mut Buffer) {
        let t = theme();
        buf.set_style(area, t.base(t.sidebar));
        let inner = area.inner(Margin::new(1, 1));
        let heading = Style::new().fg(t.faint).add_modifier(Modifier::BOLD);
        Line::styled(" MAILBOXES", heading).render(line(inner, 0), buf);
        let list = below(inner, 2);
        for (row, (index, mailbox)) in (0..list.height).zip(self.mailboxes.iter().enumerate()) {
            self.render_row(
                mailbox,
                Emphasis::of_row(index, self.selected, self.focus),
                line(list, row),
                buf,
            );
        }
        self.render_views(below(list, cells(self.mailboxes.len()) + 1), buf);
        self.render_account(line(inner, inner.height.saturating_sub(1)), buf);
    }
}

impl View {
    /// A view named `name` running `query`, not counted yet.
    pub fn new(name: String, query: Query) -> Self {
        Self {
            name,
            query,
            count: None,
        }
    }

    /// The views the settings name; their searches were checked when the settings were read.
    pub fn all(settings: &[ViewSetting]) -> Vec<Self> {
        let views = settings.iter().filter_map(|view| {
            let query = Query::parse(&view.query).ok()?;
            Some(Self::new(view.name.clone(), query))
        });
        views.collect()
    }

    /// The views shown when the settings name none.
    pub fn standard() -> Vec<Self> {
        let views = VIEWS.iter().filter_map(|&(name, query)| {
            let query = Query::parse(query).ok()?;
            Some(Self::new(name.to_owned(), query))
        });
        views.collect()
    }
}

/// One view's row, with how many messages match on the right.
fn render_view(view: &View, emphasis: Emphasis, area: Rect, buf: &mut Buffer) {
    let t = theme();
    buf.set_style(area, Style::new().bg(emphasis.background(t.sidebar)));
    let (edge, name) = match emphasis {
        Emphasis::Focused => ("▌", Style::new().fg(t.fg).add_modifier(Modifier::BOLD)),
        Emphasis::Unfocused => (" ", Style::new().fg(t.fg).add_modifier(Modifier::BOLD)),
        Emphasis::Plain => (" ", Style::new().fg(t.dim)),
    };
    let label = vec![
        Span::styled(edge, Style::new().fg(t.accent)),
        Span::styled("⌕ ", Style::new().fg(t.accent)),
        Span::styled(view.name.clone(), name),
    ];
    Line::from(label).render(area, buf);
    if let Some(count) = view.count {
        render_count(count, Style::new().fg(t.dim), area, buf);
    }
}

/// A count at the right edge of a row.
fn render_count(count: usize, style: Style, area: Rect, buf: &mut Buffer) {
    Line::styled(format!("{count} "), style)
        .right_aligned()
        .render(area, buf);
}

impl Sidebar {
    /// One mailbox's row; the open one is filled, with its unread count on the right.
    fn render_row(&self, mailbox: &Mailbox, emphasis: Emphasis, area: Rect, buf: &mut Buffer) {
        let t = theme();
        buf.set_style(area, Style::new().bg(emphasis.background(t.sidebar)));
        let (edge, name) = match emphasis {
            Emphasis::Focused => ("▌", Style::new().fg(t.fg).add_modifier(Modifier::BOLD)),
            Emphasis::Unfocused => (" ", Style::new().fg(t.fg).add_modifier(Modifier::BOLD)),
            Emphasis::Plain => (" ", Style::new().fg(t.dim)),
        };
        let label = vec![
            Span::styled(edge, Style::new().fg(t.accent)),
            Span::raw(format!("{} ", icon(mailbox.role()))),
            Span::styled(mailbox.label().to_owned(), name),
        ];
        Line::from(label).render(area, buf);
        let unread = self.unread.get(&mailbox.id).copied();
        if let Some(count) = unread.filter(|&count| count > 0) {
            let style = Style::new().fg(t.unread).add_modifier(Modifier::BOLD);
            render_count(count, style, area, buf);
        }
    }

    /// The saved searches under their own heading, stopping short of the account line.
    fn render_views(&self, area: Rect, buf: &mut Buffer) {
        let heading = Style::new().fg(theme().faint).add_modifier(Modifier::BOLD);
        if self.views.is_empty() || area.height < 4 {
            return;
        }
        Line::styled(" VIEWS", heading).render(line(area, 0), buf);
        let rows = 2..area.height.saturating_sub(1);
        for (row, (index, view)) in rows.zip(self.views.iter().enumerate()) {
            let index = self.mailboxes.len() + index;
            let emphasis = Emphasis::of_row(index, self.selected, self.focus);
            render_view(view, emphasis, line(area, row), buf);
        }
    }

    /// The account's name with a status dot.
    fn render_account(&self, area: Rect, buf: &mut Buffer) {
        let t = theme();
        let (dot, color, note) = match self.connection {
            Connection::Untried => (" ○ ", t.faint, ""),
            Connection::Up => (" ● ", t.ok, ""),
            Connection::Down => (" ○ ", t.error, " · offline"),
        };
        let dot = Span::styled(dot, Style::new().fg(color));
        let name = format!("{}{note}", self.account);
        let account = vec![dot, Span::styled(name, Style::new().fg(t.dim))];
        Line::from(account).render(area, buf);
    }
}

#[cfg(test)]
mod tests {
    use insta::assert_snapshot;
    use rstest::rstest;

    use super::*;
    use crate::mail::fixtures::mailbox;
    use crate::ui::test_support::render;

    fn sidebar() -> Sidebar {
        let mut sidebar = Sidebar::new("demo".into(), Vec::new());
        sidebar.set_mailboxes(vec![
            mailbox("Trash", Some("trash")),
            mailbox("Projects", None),
            mailbox("INBOX", Some("inbox")),
            mailbox("Archive", None),
            mailbox("Sent", Some("sent")),
        ]);
        let query = Query::parse("from:dependabot").expect("a search");
        sidebar.connection = Connection::Up;
        sidebar.views.push(View::new("Dep bumps".into(), query));
        sidebar
    }

    #[test]
    fn mailboxes_sort_by_role_with_the_inbox_open_and_the_account_below() {
        let mut sidebar = sidebar();
        sidebar.focus = PaneFocus::Focused;
        sidebar.set_unread("INBOX".into(), 3);

        let screen = render(22, 14, |area, buf| (&sidebar).render(area, buf));

        assert_snapshot!(screen, @"

         MAILBOXES

        ▌↓ INBOX          3
         ↑ Sent
         ▤ Archive
         ▫ Projects
         ✕ Trash

         VIEWS

         ⌕ Dep bumps
         ● demo
        ");
    }

    #[rstest]
    #[case::down(Movement::Down, "Sent", true)]
    #[case::up_at_the_top(Movement::Up, "INBOX", false)]
    #[case::bottom_is_a_view_of_the_inbox(Movement::Bottom, "INBOX", true)]
    fn moving_opens_another_mailbox(
        #[case] movement: Movement,
        #[case] open: &str,
        #[case] changed: bool,
    ) {
        let mut sidebar = sidebar();

        let moved = sidebar.navigate(movement);

        assert_eq!(
            (sidebar.current().map(|m| m.name.as_str()), moved),
            (Some(open), changed)
        );
    }

    #[rstest]
    #[case::the_heading(1, None)]
    #[case::the_second_mailbox(4, Some("Sent"))]
    #[case::the_views_heading(9, None)]
    #[case::the_first_view(11, Some("Dep bumps"))]
    #[case::below_everything(12, None)]
    fn a_click_selects_the_row_under_it(#[case] row: u16, #[case] selected: Option<&str>) {
        let mut sidebar = sidebar();

        let changed = sidebar.click(row);

        let open = sidebar.view().map(|view| view.name.as_str());
        let open = open.or_else(|| sidebar.current().map(Mailbox::label));
        assert_eq!(changed.then_some(open).flatten(), selected);
    }

    #[test]
    fn closing_a_view_returns_to_the_inbox_it_searches() {
        let mut sidebar = sidebar();
        sidebar.select_view(0);
        let open = sidebar.view().map(|view| view.name.clone());

        sidebar.close_view();

        assert_eq!(open.as_deref(), Some("Dep bumps"));
        assert_eq!(
            (
                sidebar.view().is_none(),
                sidebar.current().map(Mailbox::role)
            ),
            (true, Some(Role::Inbox))
        );
    }

    #[test]
    fn a_role_finds_its_mailbox_by_name_when_the_backend_gives_none() {
        let sidebar = sidebar();

        assert_eq!(
            sidebar.find(Role::Archive).map(|m| m.name.as_str()),
            Some("Archive")
        );
    }

    #[rstest]
    #[case::not_yet_known(Connection::Untried, "○ demo")]
    #[case::answering(Connection::Up, "● demo")]
    #[case::gone(Connection::Down, "○ demo · offline")]
    fn the_dot_is_full_only_while_the_backend_answers(
        #[case] connection: Connection,
        #[case] shown: &str,
    ) {
        let sidebar = Sidebar {
            connection,
            ..sidebar()
        };

        let screen = render(24, 12, |area, buf| sidebar.render(area, buf));

        assert_eq!(screen.lines().last().map(str::trim), Some(shown));
    }
}
