//! Drawing the app: the title bar, the main area for the focus or the draft, the status bar, and
//! any overlay on top.

use ratatui::Frame;
use ratatui::layout::Flex;
use ratatui::prelude::*;

use super::action::{Action, ReadAction};
use super::invitations::answer_panel;
use super::keymap::Context;
use super::mouse::Panes;
use super::navigation::{Focus, Shown};
use super::overlay::Overlay;
use super::rules::MakingRule;
use super::{App, keymap};
use crate::settings::SidebarPlace;
use crate::ui::backdrop::Backdrop;
use crate::ui::help::Help;
use crate::ui::layout::Placeholder;
use crate::ui::progress::Progress;
use crate::ui::reader::{ChipKeys, Measure};
use crate::ui::status::Status;
use crate::ui::theme;
use crate::ui::topbar::TopBar;

/// The narrowest terminal that shows all three panes; narrower ones show one at a time.
const THREE_PANES: u16 = 110;

/// The width of a message shown alone.
const ONE_BY_ONE_WIDTH: u16 = 92;

/// The narrowest a message can be set to wrap.
const NARROWEST: u16 = 20;

/// The sidebar's width.
const SIDEBAR_WIDTH: u16 = 22;

/// The list's share of the height above the reader.
const STACKED_LIST_PERCENT: u16 = 45;

/// The list's share of the width beside the reader.
const LIST_PERCENT: u16 = 38;

/// The keys for the header card's chips, as they are bound now.
fn chip_keys() -> ChipKeys {
    let key = |action| Context::List.key_label(Action::Read(action));
    ChipKeys {
        suggested: key(ReadAction::Suggested),
        unsubscribe: key(ReadAction::Unsubscribe),
        conversation: key(ReadAction::Conversation),
        images: key(ReadAction::Images),
    }
}

impl App {
    /// Draws the whole screen.
    pub(super) fn render(&mut self, frame: &mut Frame<'_>) {
        let [top, main, bottom] = Layout::vertical([
            Constraint::Length(1),
            Constraint::Fill(1),
            Constraint::Length(1),
        ])
        .areas(frame.area());
        frame.render_widget(self.top_bar(), top);
        self.panes = Panes::default();
        self.reader.keys = chip_keys();
        let invitation = self.reader.invitation();
        self.reader.fit = invitation.and_then(|event| self.planner.fit(event));
        self.reader.widest = match self.measure {
            Measure::Set => Some(self.settings.read.width.max(NARROWEST)),
            Measure::Pane => None,
        };
        self.render_main(frame, main);
        self.render_status(frame, bottom);
        if self.overlay.as_ref().is_some_and(Overlay::dims_the_screen) {
            frame.render_widget(Backdrop, top.union(main));
        }
        self.render_drawer(frame, main);
        self.render_overlay(frame, main);
        self.reader.pictures.draw(frame.buffer_mut());
    }

    /// The title bar.
    fn top_bar(&self) -> TopBar<'_> {
        let place = if self.drafting.is_open() {
            "Compose"
        } else {
            self.list.title.as_str()
        };
        TopBar {
            account: &self.sidebar.account,
            place,
            busy: self.doing(),
            standing: self.standing(),
            tick: self.tick,
        }
    }

    /// The draft under review, three panes, or the focused pane alone when zoomed or on a
    /// narrow terminal.
    fn render_main(&mut self, frame: &mut Frame<'_>, area: Rect) {
        if let Some(composer) = self.drafting.composer() {
            frame.render_widget(composer, area);
        } else if let Some(total) = self.one_by_one {
            self.render_one_by_one(frame, area, total);
        } else if area.width < THREE_PANES || self.shown == Shown::Focused {
            self.render_alone(frame, area);
        } else if self.stacked {
            self.render_stacked(frame, area);
        } else {
            self.list.columns = false;
            self.reader.dense = false;
            let [sidebar, list, reader] = Layout::horizontal([
                Constraint::Length(self.sidebar_width()),
                Constraint::Percentage(LIST_PERCENT),
                Constraint::Fill(1),
            ])
            .areas(area);
            self.panes.sidebar = sidebar;
            frame.render_widget(&self.sidebar, sidebar);
            self.panes.list = list;
            frame.render_widget(&mut self.list, list);
            self.panes.reader = reader;
            frame.render_widget(&mut self.reader, reader);
        }
    }

    /// The columns the sidebar takes beside the other panes.
    fn sidebar_width(&self) -> u16 {
        if self.sidebar_place == SidebarPlace::Shown || self.focus == Focus::Sidebar {
            SIDEBAR_WIDTH
        } else {
            0
        }
    }

    /// The sidebar, and beside it a full-width list of one-line rows over the reader.
    fn render_stacked(&mut self, frame: &mut Frame<'_>, area: Rect) {
        let [sidebar, right] = Layout::horizontal([
            Constraint::Length(self.sidebar_width()),
            Constraint::Fill(1),
        ])
        .areas(area);
        let [list, reader] = Layout::vertical([
            Constraint::Percentage(STACKED_LIST_PERCENT),
            Constraint::Fill(1),
        ])
        .areas(right);
        self.list.columns = true;
        self.reader.dense = true;
        self.panes.sidebar = sidebar;
        frame.render_widget(&self.sidebar, sidebar);
        self.panes.list = list;
        frame.render_widget(&mut self.list, list);
        self.panes.reader = reader;
        frame.render_widget(&mut self.reader, reader);
    }

    /// The message alone in a centred column, under how far through the mailbox it is.
    fn render_one_by_one(&mut self, frame: &mut Frame<'_>, area: Rect, total: usize) {
        self.reader.dense = false;
        let progress = Progress {
            total,
            left: self.list.len(),
            next: self
                .list
                .next_after()
                .map(|next| format!("{} · {}", next.sender(), next.subject_or_placeholder())),
        };
        let width = area.width.min(ONE_BY_ONE_WIDTH);
        let [column] = Layout::horizontal([Constraint::Length(width)])
            .flex(Flex::Center)
            .areas(area);
        let [bar, reader] =
            Layout::vertical([Constraint::Length(4), Constraint::Fill(1)]).areas(column);
        let theme = theme();
        frame.buffer_mut().set_style(area, theme.base(theme.bg));
        frame.render_widget(&progress, bar);
        if progress.left == 0 {
            frame.render_widget(Placeholder("All clear. esc goes back."), reader);
        } else {
            self.panes.reader = reader;
            frame.render_widget(&mut self.reader, reader);
        }
    }

    /// One pane at a time; the sidebar sits beside the list, whose rows are one line where they
    /// fit.
    fn render_alone(&mut self, frame: &mut Frame<'_>, area: Rect) {
        self.list.columns = area.width >= THREE_PANES;
        self.reader.dense = false;
        match self.focus {
            Focus::Sidebar => {
                let [sidebar, list] =
                    Layout::horizontal([Constraint::Length(SIDEBAR_WIDTH), Constraint::Fill(1)])
                        .areas(area);
                self.panes.sidebar = sidebar;
                frame.render_widget(&self.sidebar, sidebar);
                self.panes.list = list;
                frame.render_widget(&mut self.list, list);
            }
            Focus::List => {
                self.panes.list = area;
                frame.render_widget(&mut self.list, area);
            }
            Focus::Reader => {
                self.panes.reader = area;
                frame.render_widget(&mut self.reader, area);
            }
        }
    }

    /// The notice, else the key hints for where keys go now. A long notice covers the lines above
    /// `area` too.
    fn render_status(&self, frame: &mut Frame<'_>, area: Rect) {
        let hints = self.context().hints();
        let status = self
            .notice
            .as_ref()
            .map_or(Status::Hints(&hints), super::notice::Notice::status);
        let height = status.height(area.width).min(area.bottom());
        let area = Rect {
            y: area.bottom() - height,
            height,
            ..area
        };
        frame.render_widget(status, area);
    }

    /// The open overlay, over the main area. The drawer is drawn on its own, as it keeps its scroll
    /// within its text.
    #[expect(clippy::too_many_lines, reason = "one arm per overlay")]
    fn render_overlay(&self, frame: &mut Frame<'_>, area: Rect) {
        match &self.overlay {
            None | Some(Overlay::Conversation(_)) => {}
            Some(Overlay::Help) => frame.render_widget(Help(&keymap::help()), area),
            Some(
                Overlay::Picker(picker, _)
                | Overlay::Sender(picker)
                | Overlay::Labels(picker, _)
                | Overlay::Rule(MakingRule::Match(picker)),
            ) => {
                frame.render_widget(picker, area);
            }
            Some(Overlay::Finder(picker) | Overlay::Contacts(picker)) => {
                frame.render_widget(picker, area);
            }
            Some(Overlay::Agenda(panel)) => frame.render_widget(panel, area),
            Some(Overlay::Event(form) | Overlay::Task(form)) => frame.render_widget(form, area),
            Some(Overlay::Theme(picker)) => frame.render_widget(picker, area),
            Some(Overlay::Go) => frame.render_widget(&self.go_panel(), area),
            Some(Overlay::Copy) => frame.render_widget(&self.copy_panel(), area),
            Some(Overlay::Answer) => frame.render_widget(&answer_panel(), area),
            Some(Overlay::Similar(picker)) => frame.render_widget(picker, area),
            Some(Overlay::Rule(MakingRule::Do(picker, _))) => frame.render_widget(picker, area),
            Some(Overlay::Recipients(field, _)) => frame.render_widget(field, area),
            Some(Overlay::QuickReply(reply)) => {
                let reader = self.panes.reader;
                let under = if reader.is_empty() { area } else { reader };
                frame.render_widget(&reply.field, under);
            }
            Some(Overlay::Detach(picker)) => frame.render_widget(picker, area),
            Some(Overlay::Attachment(picker, _)) => frame.render_widget(picker, area),
            Some(Overlay::Masked(picker)) => frame.render_widget(picker, area),
            Some(Overlay::MaskedChoice(picker, _)) => frame.render_widget(picker, area),
            Some(Overlay::Scheduled(picker)) => frame.render_widget(picker, area),
            Some(Overlay::When(picker, _)) => frame.render_widget(picker, area),
            Some(Overlay::Prompt(prompt, _)) => frame.render_widget(prompt, area),
            Some(Overlay::Confirm(confirm, _)) => frame.render_widget(confirm, area),
        }
    }
}
