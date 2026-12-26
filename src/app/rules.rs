//! Rules at work: on new mail in the inbox as it arrives, on the open mailbox when asked, and made
//! from the selected message.

use std::fs;
use std::io::Write as _;

use anyhow::{Context as _, Result};
use jiff::Timestamp;
use ratatui::crossterm::event::KeyEvent;

use super::App;
use super::outbox::Undo;
use super::overlay::{ConfirmFor, Overlay};
use super::triage::plural;
use crate::mail::{Envelope, FlagChange, FlagUpdate, Keyword, Role, Selection, Transfer};
use crate::model::{Change, Deed, Rule, deeds_for};
use crate::settings::{Settings, Watch};
use crate::store::Errand;
use crate::ui::overlay::{Confirm, Outcome, Picker};

/// What is being chosen while a rule is made.
pub enum MakingRule {
    /// Which messages it is for, as a search.
    Match(Picker<String>),

    /// What it does with those this search matches.
    Do(Picker<Deed>, String),
}

impl App {
    /// Applies the rules to mail that just arrived in `mailbox`.
    pub(super) fn file_arrivals(&mut self, mailbox: &str, arrived: &[Envelope]) {
        let (muted, arrived): (Vec<&Envelope>, Vec<&Envelope>) = arrived
            .iter()
            .partition(|envelope| self.arrives_muted(mailbox, envelope));
        self.file_muted(mailbox, &muted);
        let rules = self.settings.rules.clone();
        let done = self.apply_rules(&rules, mailbox, &arrived);
        if done > 0 {
            self.info(format!(
                "Rules took care of {done} message{} · u to undo",
                plural(done)
            ));
        }
    }

    /// Whether a rule takes care of `envelope`, new in `mailbox`, or its conversation is muted.
    pub(super) fn is_filed(&self, mailbox: &str, envelope: &Envelope) -> bool {
        self.arrives_muted(mailbox, envelope)
            || !deeds_for(&self.settings.rules, envelope).is_empty()
    }

    /// Does what `rules` say with `envelopes` of `mailbox`, answering how many they matched.
    fn apply_rules(&mut self, rules: &[Rule], mailbox: &str, envelopes: &[&Envelope]) -> usize {
        let mut work: Vec<(&Deed, Vec<&Envelope>)> = Vec::new();
        let mut matched = 0;
        for &envelope in envelopes {
            let deeds = deeds_for(rules, envelope);
            matched += usize::from(!deeds.is_empty());
            for deed in deeds {
                match work.iter_mut().find(|(done, _)| *done == deed) {
                    Some((_, messages)) => messages.push(envelope),
                    None => work.push((deed, vec![envelope])),
                }
            }
        }
        // Flags first: a message that moves may get another id.
        work.sort_by_key(|(deed, _)| deed.files());
        let undo: Vec<Undo> = work
            .into_iter()
            .filter_map(|(deed, messages)| self.carry_out(deed, mailbox, &messages))
            .collect();
        if !undo.is_empty() {
            self.outbox.remember(Undo::Several(undo));
            self.show_list();
        }
        matched
    }

    /// Does one thing with `messages`, answering how to undo it; `None` when it can't be done.
    fn carry_out(&mut self, deed: &Deed, mailbox: &str, messages: &[&Envelope]) -> Option<Undo> {
        match deed {
            Deed::Read => self.set_by_rule(Keyword::Seen, mailbox, messages),
            Deed::Flag => self.set_by_rule(Keyword::Flagged, mailbox, messages),
            Deed::Archive => {
                let archive = self.sidebar.find(Role::Archive).map(|a| a.id.clone());
                self.move_by_rule(archive.as_deref(), "archive", mailbox, messages)
            }
            Deed::Move(name) => {
                let to = self.sidebar.id_of(name);
                self.move_by_rule(to.as_deref(), name, mailbox, messages)
            }
            Deed::Delete => {
                let (selection, message_ids) = select(mailbox, messages);
                let errand = Errand::Delete {
                    selection: selection.clone(),
                    message_ids,
                };
                Some(self.file(errand, selection))
            }
        }
    }

    /// Sets `keyword` on those of `messages` that lack it.
    pub(super) fn set_by_rule(
        &mut self,
        keyword: Keyword,
        mailbox: &str,
        messages: &[&Envelope],
    ) -> Option<Undo> {
        let lacking: Vec<&Envelope> = messages
            .iter()
            .copied()
            .filter(|envelope| !envelope.has(keyword))
            .collect();
        if lacking.is_empty() {
            return None;
        }
        let (selection, _) = select(mailbox, &lacking);
        let update = |change| FlagUpdate {
            selection: selection.clone(),
            keyword,
            change,
        };
        self.send_flag(update(FlagChange::Add));
        Some(Undo::Flag(update(FlagChange::Remove)))
    }

    /// Moves `messages` to `to`, which the rule calls `name`.
    pub(super) fn move_by_rule(
        &mut self,
        to: Option<&str>,
        name: &str,
        mailbox: &str,
        messages: &[&Envelope],
    ) -> Option<Undo> {
        let Some(to) = to else {
            self.error(format!("A rule moves mail to {name}, which doesn't exist"));
            return None;
        };
        if to == mailbox {
            return None;
        }
        let (from, message_ids) = select(mailbox, messages);
        let transfer = Transfer {
            from: from.clone(),
            to: to.to_owned(),
            marks: Vec::new(),
        };
        let errand = Errand::Move {
            transfer,
            message_ids,
        };
        Some(self.file(errand, from))
    }

    /// Queues an errand taking `selection` out of its mailbox, without a word.
    fn file(&mut self, errand: Errand, selection: Selection) -> Undo {
        let effect = self
            .boxes
            .change(selection.mailbox, selection.ids, Change::Leave);
        let due = Timestamp::now() + self.grace();
        Undo::Errand(self.add_errand(errand, Some(effect), due))
    }

    /// Asks before running every rule on the open mailbox, saying how many messages they match.
    pub(super) fn confirm_rules(&mut self) {
        if self.is_everywhere() {
            self.error("Rules run on one mailbox; open it first");
            return;
        }
        let rules = self.settings.rules.clone();
        self.confirm_run(rules, "the rules");
    }

    /// Asks before running `rules`, called `name`, on the open mailbox.
    fn confirm_run(&mut self, rules: Vec<Rule>, name: &str) {
        if self.is_everywhere() {
            return;
        }
        let listed = self.boxes.visible(&self.mailbox(), None, None);
        let matching = listed
            .iter()
            .filter(|envelope| !deeds_for(&rules, envelope).is_empty());
        let count = matching.count();
        if count == 0 {
            self.info(format!("Nothing here matches {name}"));
            return;
        }
        let question = format!("Run {name} on {count} message{} here?", plural(count));
        self.overlay = Some(Overlay::Confirm(
            Confirm::new(question),
            ConfirmFor::RunRules(rules),
        ));
    }

    /// Runs `rules` on the open mailbox.
    pub(super) fn run_rules(&mut self, rules: &[Rule]) {
        let mailbox = self.mailbox();
        let listed = self.boxes.visible(&mailbox, None, None);
        let done = self.apply_rules(rules, &mailbox, &listed.iter().collect::<Vec<_>>());
        self.info(format!(
            "Done with {done} message{} · u to undo",
            plural(done)
        ));
    }

    /// Asks what the messages a new rule is for have in common with the selected one.
    pub(super) fn make_rule(&mut self) {
        let Some(envelope) = self.list.current() else {
            return;
        };
        let items = searches_like(envelope)
            .into_iter()
            .map(|search| (search.clone(), search))
            .collect();
        let picker = Picker::new("New rule: which messages?", items);
        self.overlay = Some(Overlay::Rule(MakingRule::Match(picker)));
    }

    /// A key while a rule is made.
    pub(super) fn on_rule_key(&mut self, making: MakingRule, key: KeyEvent) {
        match making {
            MakingRule::Match(mut picker) => match picker.handle(key) {
                Outcome::Open => {
                    self.overlay = Some(Overlay::Rule(MakingRule::Match(picker)));
                }
                Outcome::Cancelled => {}
                Outcome::Done(search) => self.pick_deed(search),
            },
            MakingRule::Do(mut picker, search) => match picker.handle(key) {
                Outcome::Open => {
                    self.overlay = Some(Overlay::Rule(MakingRule::Do(picker, search)));
                }
                Outcome::Cancelled => {}
                Outcome::Done(deed) => self.add_rule(&search, &deed),
            },
        }
    }

    /// Asks what the new rule does with what `search` matches.
    fn pick_deed(&mut self, search: String) {
        let mut items = vec![
            ("Archive".to_owned(), Deed::Archive),
            ("Mark read".to_owned(), Deed::Read),
            ("Flag".to_owned(), Deed::Flag),
            ("Delete".to_owned(), Deed::Delete),
        ];
        let others = self
            .sidebar
            .mailboxes()
            .iter()
            .filter(|mailbox| mailbox.role() == Role::Other);
        items.extend(others.map(|mailbox| {
            let label = mailbox.label().to_owned();
            (format!("Move to {label}"), Deed::Move(label))
        }));
        let picker = Picker::new(format!("{search}: do what?"), items);
        self.overlay = Some(Overlay::Rule(MakingRule::Do(picker, search)));
    }

    /// Adds a rule to the settings file, then offers to run it on the open mailbox.
    fn add_rule(&mut self, search: &str, deed: &Deed) {
        match write_rule(&self.settings, search, deed) {
            Ok(settings) => {
                self.settings = settings;
                self.watch = Watch::new(&self.settings.path);
                self.info("New mail will follow this rule");
                let rule = self.settings.rules.last().cloned();
                self.confirm_run(rule.into_iter().collect(), "this rule");
            }
            Err(error) => self.error(format!("{error:#}")),
        }
    }
}

/// Searches that match `envelope` and others like it, narrowest last.
fn searches_like(envelope: &Envelope) -> Vec<String> {
    let mut searches = Vec::new();
    let subject = envelope.subject.as_deref().unwrap_or_default();
    let quoted = |text: &str| text.replace(['"', '\\'], " ").trim().to_owned();
    if let Some(sender) = envelope.from.first() {
        searches.push(format!("from:{}", sender.email));
        if let Some((_, domain)) = sender.email.split_once('@') {
            searches.push(format!("from:\"@{domain}\""));
        }
        if let Some(name) = sender.name.as_deref().filter(|name| !name.is_empty()) {
            searches.push(format!("from:\"{}\"", quoted(name)));
        }
    }
    if let Some((source, _)) = subject.split_once(']').filter(|_| subject.starts_with('[')) {
        searches.push(format!("subject:\"{}]\"", quoted(source)));
    }
    if !quoted(subject).is_empty() {
        searches.push(format!("subject:\"{}\"", quoted(subject)));
    }
    searches
}

/// `messages` of `mailbox` as commands name them, and their `Message-ID`s.
fn select(mailbox: &str, messages: &[&Envelope]) -> (Selection, Vec<String>) {
    let ids = messages.iter().map(|envelope| envelope.id.clone());
    let message_ids = messages
        .iter()
        .filter_map(|envelope| envelope.message_id.clone());
    let selection = Selection {
        mailbox: mailbox.to_owned(),
        ids: ids.collect(),
    };
    (selection, message_ids.collect())
}

/// Adds a rule at the end of the settings file, whose comments and layout stay as they are, and
/// answers the settings with it.
fn write_rule(settings: &Settings, search: &str, deed: &Deed) -> Result<Settings> {
    let path = &settings.path;
    let dir = path
        .parent()
        .context("no settings file to add the rule to")?;
    fs::create_dir_all(dir).with_context(|| format!("create {}", dir.display()))?;
    let text = |text: &str| toml::Value::String(text.to_owned());
    let rule = format!(
        "\n[[rules]]\nmatch = {}\ndo = [{}]\n",
        text(search),
        text(&deed.to_string())
    );
    let mut file = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .with_context(|| format!("open {}", path.display()))?;
    file.write_all(rule.as_bytes())
        .with_context(|| format!("write {}", path.display()))?;
    Settings::load(path)
}

#[cfg(test)]
mod tests {
    use super::super::tests::{app, press, settle};
    use super::*;
    use crate::model::Query;

    /// The app with these rules.
    fn with_rules(app: &mut App, rules: &str) {
        app.settings.rules = toml::from_str::<Settings>(rules).expect("rules").rules;
    }

    #[test]
    fn a_rule_files_what_arrives_and_undo_brings_it_back() {
        let (_dir, mut app) = app();
        with_rules(
            &mut app,
            "[[rules]]\nmatch = 'from:ada'\ndo = ['flag', 'archive']",
        );
        let inbox = app.mailbox();
        let listed = app.boxes.visible(&inbox, None, None);
        let mine = |app: &App| {
            let query = Query::parse("from:ada").expect("a search");
            app.boxes.visible(&inbox, Some(&query), None)
        };
        let before = mine(&app);

        app.file_arrivals(&inbox, &listed);
        settle(&mut app);
        let filed = mine(&app).len();
        press(&mut app, "u");

        assert_eq!((filed, mine(&app)), (0, before));
    }

    #[test]
    fn a_rule_made_from_a_message_is_written_where_the_comments_stay() {
        let (dir, mut app) = app();
        let path = dir.path().join("settings/config.toml");
        fs::create_dir_all(path.parent().expect("a directory")).expect("created");
        fs::write(&path, "# mine\n[undo]\nseconds = 9\n").expect("written");
        app.settings = Settings::load(&path).expect("settings");

        press(&mut app, "M");
        app.on_key(KeyEvent::from(ratatui::crossterm::event::KeyCode::Enter));
        app.on_key(KeyEvent::from(ratatui::crossterm::event::KeyCode::Enter));

        let text = fs::read_to_string(&path).expect("the settings");
        assert!(text.starts_with("# mine\n[undo]\nseconds = 9\n"), "{text}");
        assert_eq!(app.settings.rules.len(), 1);
        assert!(matches!(app.overlay, Some(Overlay::Confirm(..))));
    }

    #[test]
    fn every_search_offered_for_a_rule_matches_the_message() {
        let (_dir, app) = app();

        for envelope in app.boxes.visible(&app.mailbox(), None, None) {
            for search in searches_like(&envelope) {
                let query = Query::parse(&search).expect("a search");
                assert!(query.matches(&envelope), "{search}: {envelope:?}");
            }
        }
    }
}
