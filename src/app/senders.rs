//! Which of the user's addresses a draft goes out from: a reply from the one it was written to, and
//! any draft from one picked on the review screen.

use ratatui::crossterm::event::KeyEvent;

use super::App;
use super::overlay::Overlay;
use crate::mail::{Address, ComposeKind, Draft, email_of};
use crate::ui::overlay::{Outcome, Picker};

impl App {
    /// The addresses the open account sends from: its own, then those the settings add. One
    /// without a name goes by the account's.
    fn senders(&self) -> Vec<String> {
        let account = &self.sidebar.account;
        let own = self.accounts.address(account);
        let name = own.as_ref().and_then(|own| own.name.clone());
        let named = |sender: &String| {
            if sender.contains('<') {
                return sender.clone();
            }
            let (name, email) = (name.clone(), sender.clone());
            Address { name, email }.written()
        };
        let added = self.settings.senders.get(account).into_iter().flatten();
        let own = own.as_ref().map(Address::written);
        own.into_iter().chain(added.map(named)).collect()
    }

    /// Asks which address the draft goes out from, starting at the one it has.
    pub(super) fn pick_sender(&mut self) {
        let senders = self.senders();
        if senders.len() < 2 {
            self.info("Your other addresses go under [senders] in the settings");
            return;
        }
        let current = self.drafting.composer().and_then(|c| c.draft.from.clone());
        let items = senders.into_iter().map(|sender| (sender.clone(), sender));
        let picker = Picker::new("Send from", items.collect())
            .starting_at(|sender| current.as_deref().is_some_and(|from| same(from, sender)));
        self.overlay = Some(Overlay::Sender(picker));
    }

    /// A key for the picker of addresses to send from.
    pub(super) fn on_sender_key(&mut self, mut picker: Picker<String>, key: KeyEvent) {
        match picker.handle(key) {
            Outcome::Open => self.overlay = Some(Overlay::Sender(picker)),
            Outcome::Cancelled => {}
            Outcome::Done(sender) => {
                if let Some(draft) = self.drafting.draft_mut() {
                    draft.from = Some(sender);
                    self.keep_draft();
                }
            }
        }
    }

    /// Has a reply go out from the address the message shown was sent to, when that is one of the
    /// user's, rather than telling its sender of another.
    pub(super) fn answer_as_addressed(&self, draft: &mut Draft) {
        let ComposeKind::Reply { source, .. } = &draft.kind else {
            return;
        };
        let answered = self.reader.message().filter(|shown| shown.id == source.id);
        let Some(headers) = answered.map(|message| &message.headers) else {
            return;
        };
        let addressed = |sender: &String| {
            let mut sent_to = headers.to.iter().chain(&headers.cc);
            sent_to.any(|address| same(&address.email, sender))
        };
        if let Some(sender) = self.senders().into_iter().find(addressed) {
            // A reply to all leaves out only the account's own address.
            draft.cc.retain(|copy| !same(copy, &sender));
            if draft.to.iter().any(|to| !same(to, &sender)) {
                draft.to.retain(|to| !same(to, &sender));
            }
            draft.from = Some(sender);
        }
    }
}

/// Whether two addresses are the same, whatever names go with them.
fn same(one: &str, other: &str) -> bool {
    email_of(one).eq_ignore_ascii_case(email_of(other))
}

#[cfg(test)]
mod tests {
    use ratatui::crossterm::event::KeyCode;
    use rstest::rstest;

    use super::super::tests::{app, press, screen, settle};
    use super::*;
    use crate::mail::{MessageRef, ReplyScope};

    /// The app with two more addresses.
    fn with_senders() -> (tempfile::TempDir, App) {
        let (dir, mut app) = app();
        let senders = ["rae@club.test", "Shop <shop@club.test>"];
        let senders = senders.map(ToOwned::to_owned).to_vec();
        app.settings.senders.insert("demo".to_owned(), senders);
        (dir, app)
    }

    /// A reply to all of a message shown that was sent to `to`.
    fn reply_to_all(app: &mut App, to: &[&str]) -> Draft {
        let mut message = app.reader.message().expect("a message").clone();
        let address = |email: &&str| Address {
            name: None,
            email: (*email).to_owned(),
        };
        message.headers.to = to.iter().map(address).collect();
        let source = MessageRef {
            mailbox: "INBOX".into(),
            id: message.id.clone(),
        };
        app.reader.show(message);
        let scope = ReplyScope::All;
        let kind = ComposeKind::Reply { source, scope };
        let mut draft = Draft::from_template(kind, crate::mail::Template::default());
        draft.from = Some("Rae Field <rae@nitidus.test>".to_owned());
        draft.to = vec!["ada@x.test".to_owned()];
        draft.cc = to.iter().map(|&to| to.to_owned()).collect();
        draft
    }

    #[rstest]
    #[case::to_another(&["Shop@club.test", "b@x.test"], "Shop <shop@club.test>", &["b@x.test"])]
    #[case::to_none_of_them(&["list@x.test"], "Rae Field <rae@nitidus.test>", &["list@x.test"])]
    fn a_reply_comes_from_the_address_written_to(
        #[case] to: &[&str],
        #[case] from: &str,
        #[case] copies: &[&str],
    ) {
        let (_dir, mut app) = with_senders();
        let mut draft = reply_to_all(&mut app, to);

        app.answer_as_addressed(&mut draft);

        assert_eq!(draft.from.as_deref(), Some(from));
        assert_eq!(
            (draft.to, draft.cc),
            (
                vec!["ada@x.test".to_owned()],
                copies.iter().map(|&c| c.to_owned()).collect()
            )
        );
    }

    #[test]
    fn the_draft_goes_out_from_the_address_picked() {
        let (_dir, mut app) = with_senders();
        press(&mut app, "cada@x.test");
        app.on_key(KeyEvent::from(KeyCode::Enter));

        press(&mut app, "f");
        let asked = screen(&mut app);
        app.on_key(KeyEvent::from(KeyCode::Down));
        app.on_key(KeyEvent::from(KeyCode::Enter));
        settle(&mut app);

        assert!(asked.contains("shop@club.test"), "{asked}");
        let draft = &app.drafting.composer().expect("a draft").draft;
        assert_eq!(draft.from.as_deref(), Some("Rae Field <rae@club.test>"));
    }

    #[test]
    fn with_one_address_it_says_where_others_go() {
        let (_dir, mut app) = app();
        press(&mut app, "cada@x.test");
        app.on_key(KeyEvent::from(KeyCode::Enter));

        press(&mut app, "f");

        assert!(app.overlay.is_none());
        assert!(screen(&mut app).contains("[senders]"));
    }
}
