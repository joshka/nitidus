//! The form for a task. What is written goes the way events do ([`super::calendar`]).

use jiff::ZonedDateTime;
use ratatui::crossterm::event::KeyEvent;

use super::calendar::{TITLE, WHEN, series};
use super::overlay::Overlay;
use super::{App, when};
use crate::calendar::{Task, Todo, Write};
use crate::ui::overlay::{EventForm, Filled, Outcome};

impl App {
    /// Opens the form for a new task.
    pub(super) fn new_task(&mut self) {
        if self.planner.calendars(|calendar| calendar.tasks).is_empty() {
            self.error("There is no calendar for tasks, or it hasn't been listed yet");
            return;
        }
        let blank = Todo {
            title: String::new(),
            due: None,
        };
        self.open_task_form(None, &blank, None);
    }

    /// Opens the form saying `todo`, for a change to `task` or a new one in the calendar `list`.
    pub(super) fn open_task_form(
        &mut self,
        task: Option<Box<Task>>,
        todo: &Todo,
        list: Option<String>,
    ) {
        let title = task.as_ref().map_or_else(
            || "New task".to_owned(),
            |task| format!("Change task{}", series(task)),
        );
        let lists = self.planner.calendars(|calendar| calendar.tasks);
        let lists = if task.is_some() { Vec::new() } else { lists };
        let filled = Filled {
            title: todo.title.clone(),
            when: when::written_due(todo.due),
            place: String::new(),
            calendar: list,
        };
        self.planner.changing_task = task;
        self.overlay = Some(Overlay::Task(EventForm::task(title, filled, lists)));
    }

    /// A key for the form.
    pub(super) fn on_task_key(&mut self, mut form: EventForm, key: KeyEvent) {
        let filled = match form.handle(key) {
            Outcome::Open => return self.overlay = Some(Overlay::Task(form)),
            Outcome::Cancelled => return,
            Outcome::Done(filled) => filled,
        };
        match self.planned_task(&filled) {
            Ok(Some(write)) => self.write_or_ask(write),
            Ok(None) => self.info("Nothing to change"),
            Err((field, trouble)) => {
                form.refuse(field, trouble);
                self.overlay = Some(Overlay::Task(form));
            }
        }
    }

    /// The write that `filled` asks for, `None` when it changes nothing, or the field that is wrong
    /// and why.
    fn planned_task(&self, filled: &Filled) -> Result<Option<Write>, (usize, String)> {
        if filled.title.is_empty() {
            return Err((TITLE, "It needs a title".to_owned()));
        }
        let changing = self.planner.changing_task.as_ref();
        let same = changing.filter(|task| when::written_due(task.due) == filled.when);
        let due = match same {
            Some(task) => task.due,
            None if filled.when.is_empty() => None,
            None => {
                let due = when::due(&filled.when, &ZonedDateTime::now());
                Some(due.ok_or_else(|| (WHEN, format!("Not a time: {}", filled.when)))?)
            }
        };
        let title = filled.title.clone();
        let todo = Todo { title, due };
        let Some(task) = changing else {
            let list = filled.calendar.clone().unwrap_or_default();
            return Ok(Some(Write::CreateTask(list, todo)));
        };
        if task.time.is_some() && due != task.due {
            let trouble = "A task that repeats can't be moved from here";
            return Err((WHEN, trouble.to_owned()));
        }
        let differs = todo != task.plan();
        Ok(differs.then(|| Write::ChangeTask(task.clone(), todo)))
    }
}

#[cfg(test)]
mod tests {
    use ratatui::crossterm::event::KeyCode;

    use super::super::calendar::tests::{fill, planning, tap, wait};
    use super::super::tests::{press, screen};

    #[test]
    fn a_task_is_added_changed_and_deleted() {
        let (_dir, mut app) = planning();

        press(&mut app, "gct");
        press(&mut app, "Bread");
        tap(&mut app, &[KeyCode::Enter]);
        wait(&mut app);
        let added = screen(&mut app);
        tap(&mut app, &[KeyCode::Enter, KeyCode::Tab]);
        fill(&mut app, "tomorrow 17:00");
        tap(&mut app, &[KeyCode::Enter]);
        wait(&mut app);
        let changed = screen(&mut app);
        press(&mut app, "dy");
        wait(&mut app);

        assert!(added.contains("▌ ☐              Bread"), "{added}");
        assert!(changed.contains("▌ ☐ by 17:00     Bread"), "{changed}");
        let screen = screen(&mut app);
        assert!(screen.contains("✓ Deleted Bread"), "{screen}");
        assert!(!screen.contains("17:00     Bread"), "{screen}");
    }

    #[test]
    fn a_repeating_task_is_not_moved_and_renaming_it_is_asked_about() {
        let (_dir, mut app) = planning();
        press(&mut app, "gcj");
        tap(&mut app, &[KeyCode::Enter, KeyCode::Tab]);
        fill(&mut app, "tomorrow");
        tap(&mut app, &[KeyCode::Enter]);
        let refused = screen(&mut app);

        tap(&mut app, &[KeyCode::Esc]);
        press(&mut app, "gcj");
        tap(&mut app, &[KeyCode::Enter]);
        press(&mut app, "!");
        tap(&mut app, &[KeyCode::Enter]);

        assert!(refused.contains("can't be moved"), "{refused}");
        let screen = screen(&mut app);
        assert!(screen.contains("every time it repeats?"), "{screen}");
    }

    #[test]
    fn events_and_tasks_go_only_where_they_may() {
        let (_dir, mut app) = planning();

        press(&mut app, "gct");
        let task = screen(&mut app);
        tap(&mut app, &[KeyCode::Esc]);
        press(&mut app, "gcn");
        tap(&mut app, &[KeyCode::BackTab, KeyCode::Right]);

        assert!(task.contains("List       ‹ Tasks ›"), "{task}");
        let screen = screen(&mut app);
        assert!(screen.contains("Calendar   ‹ Work ›"), "{screen}");
    }
}
