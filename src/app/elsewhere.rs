//! Mail due to go out from accounts other than the open one.

use std::time::{Duration, Instant};

use jiff::Timestamp;

use super::App;
use super::triage::plural;
use crate::worker::{AccountSpec, Cleared, Request};

/// How long to leave the other accounts between looks. It is also how long one that can't be
/// reached is left alone.
const CLEAR_EVERY: Duration = Duration::from_secs(60);

impl App {
    /// Has what is due in the other accounts done, now and then.
    pub(super) fn clear_others_when_due(&mut self) {
        let recent = |last: Instant| last.elapsed() < CLEAR_EVERY;
        if self.last_clear.is_some_and(recent) {
            return;
        }
        self.last_clear = Some(Instant::now());
        let owing = self.boxes.store.owing(Timestamp::now());
        let owing = self.boxes.settle(owing).unwrap_or_default();
        if owing.iter().any(|account| *account != self.sidebar.account) {
            let spec = AccountSpec {
                accounts: self.accounts.clone(),
                account: Some(self.sidebar.account.clone()),
                database: self.database.clone(),
            };
            self.request("Sending from other accounts", Request::ClearOthers(spec));
        }
    }

    /// Says what was done in the other accounts.
    pub(super) fn others_cleared(&mut self, cleared: &Cleared) {
        if let Some(problem) = cleared.problems.first() {
            self.error(problem.clone());
        } else if cleared.sent > 0 {
            let count = cleared.sent;
            self.info(format!(
                "Sent {count} message{} from another account",
                plural(count)
            ));
        }
    }
}

#[cfg(test)]
mod tests {
    use jiff::SignedDuration;

    use super::*;
    use crate::app::Outbox;
    use crate::app::action::ComposeAction;
    use crate::app::compose::Drafting;
    use crate::app::tests::{app, settle};

    #[test]
    fn mail_waiting_in_the_account_left_goes_out_from_the_next() {
        let (_dir, mut app) = app();
        app.compose(ComposeAction::New);
        settle(&mut app);
        let mut draft = app.drafting.composer().expect("a draft").draft.clone();
        draft.to = vec!["rae@nitidus.test".into()];
        app.drafting = Drafting::default();
        app.send_later(
            Box::new(draft),
            Timestamp::now() + SignedDuration::from_secs(1),
        );
        // Forgotten here, so that leaving the account doesn't send it at once.
        app.outbox = Outbox::default();
        app.switch_account("work");
        std::thread::sleep(Duration::from_millis(1100));

        let owing = |app: &App| {
            app.boxes
                .store
                .owing(Timestamp::now())
                .expect("the journal")
        };
        let before = owing(&app);
        app.clear_others_when_due();
        settle(&mut app);

        assert_eq!((before, owing(&app)), (vec!["demo".to_owned()], vec![]));
    }
}
