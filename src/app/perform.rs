//! Performing actions: each group goes to the module that owns it.

use super::App;
use super::action::{Action, General};
use super::overlay::Overlay;

impl App {
    /// Performs `action`.
    pub(super) fn perform(&mut self, action: Action) {
        match action {
            Action::General(general) => self.general(general),
            Action::Focus(movement) => self.move_focus(movement),
            Action::Move(movement) => self.move_focused(movement),
            Action::List(list) => self.list_action(list),
            Action::Triage(triage) => self.triage(triage),
            Action::Compose(compose) => self.compose(compose),
            Action::Read(read) => self.read(read),
            Action::Mailbox(mailbox) => self.mailbox_action(mailbox),
            Action::Draft(draft) => self.draft_action(draft),
        }
    }

    /// App-wide actions.
    fn general(&mut self, general: General) {
        match general {
            General::Quit => self.quit = true,
            General::Help => self.overlay = Some(Overlay::Help),
            General::Refresh => self.refresh(),
            General::Search => self.prompt_search(),
            General::SearchEverywhere => self.prompt_search_everywhere(),
            General::Accounts => self.list_accounts(),
            General::ToggleThreads => self.toggle_threads(),
            General::ToggleCompact => self.toggle_compact(),
            General::ToggleLayout => self.toggle_layout(),
            General::ToggleWidth => self.toggle_width(),
            General::ToggleSidebar => self.toggle_sidebar(),
            General::ToggleZoom => self.toggle_zoom(),
            General::ToggleSubjects => self.toggle_subjects(),
            General::SaveView => self.prompt_save_view(),
            General::Undo => self.undo(),
            General::Redo => self.redo(),
            General::Palette => self.open_finder(),
            General::Theme => self.open_themes(),
            General::Go => self.open_go(),
            General::ToggleFocus => self.toggle_one_by_one(),
            General::ToggleBundles => self.toggle_bundles(),
            General::ToggleFold => self.toggle_fold(),
            General::Back => self.back(),
        }
    }
}
