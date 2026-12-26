//! Mail a JMAP server holds until its time, so it goes out with nitidus closed (RFC 8621 section 7
//! with the `HOLDFOR` of RFC 4865).
//!
//! No Himalaya command holds mail, but `jmap request` sends any method call. The message is added
//! to Drafts first, then submitted with a delay, which moves it to Sent at once: left in Drafts it
//! would look unsent, and another client could send it again.

mod verdict;
mod wire;

use std::collections::HashMap;

use anyhow::{Context as _, Result, bail};
use himalaya::unified::backend::Backend;
use jiff::Timestamp;
use jiff::fmt::rfc2822;
use jiff::tz::TimeZone;
use serde_json::{Value, json};

use self::wire::{Answer, Envelope, Found, Identity, Said, Subject, Submission, back_to, reason};
use super::MailClient;
use super::writing::{temporary, utf8};
use crate::mail::{Draft, Mailbox, MessageRef, Receipt, Role, Submit};

/// What a server must offer to hold mail.
const SUBMISSION: &str = "urn:ietf:params:jmap:submission";

/// A message the server sends when its time comes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HeldMail {
    /// The id of its submission.
    pub submission: String,

    /// The id of the message.
    pub message: String,

    /// Its subject.
    pub subject: String,

    /// When the server sends it.
    pub send_at: Timestamp,
}

/// What became of a message the server was asked to hold.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Hold {
    /// The server holds it.
    Held(HeldMail),

    /// The server can't hold it. It wasn't sent, and nothing is left behind.
    Kept,

    /// The server took it but sent it at once.
    SentNow,
}

/// Where held mail goes through.
struct Route {
    /// The JMAP account.
    account: String,

    /// The id of its Drafts mailbox.
    drafts: String,

    /// The id of its Sent mailbox.
    sent: String,
}

impl Route {
    /// The change that makes a draft a sent message.
    fn as_sent(&self) -> Value {
        let (drafts, sent) = (&self.drafts, &self.sent);
        json!({
            format!("mailboxIds/{drafts}"): null,
            format!("mailboxIds/{sent}"): true,
            "keywords/$draft": null,
        })
    }
}

impl MailClient {
    /// Has the server send `draft` at `at`. A server can
    /// take a message and ignore the delay, so what it says it will do decides the answer.
    pub fn hold(&mut self, draft: &Draft, at: Timestamp) -> Result<Hold> {
        let Some(route) = self.route(at)? else {
            return Ok(Hold::Kept);
        };
        let message = self.add_dated(draft, at, &route.drafts)?;
        let submission = match self.submit_held(&route, &message, at) {
            Ok(id) => self.recorded(&route.account, &id)?,
            Err(error) => self.recorded_after_all(&route, &message, error)?,
        };
        let hold = self.judge(&route.account, &message, &draft.subject, submission, at)?;
        if !matches!(hold, Hold::Held(_)) {
            self.ignores_delays = true;
        }
        if hold != Hold::Kept {
            self.after_submit(draft, Submit::Send);
        }
        Ok(hold)
    }

    /// Where a message to be sent at `at` goes through, `None` when the server can't hold it.
    fn route(&mut self, at: Timestamp) -> Result<Option<Route>> {
        if self.ignores_delays {
            return Ok(None);
        }
        let ahead = at.as_second() - Timestamp::now().as_second();
        let holds = self.holds_mail()?.filter(|&(_, longest)| ahead <= longest);
        let Some((account, _)) = holds else {
            return Ok(None);
        };
        let mailboxes = self.list_mailboxes()?;
        let drafts = in_role(&mailboxes, Role::Drafts);
        let route = drafts.zip(in_role(&mailboxes, Role::Sent));
        Ok(route.map(|(drafts, sent)| Route {
            account,
            drafts: drafts.to_owned(),
            sent: sent.to_owned(),
        }))
    }

    /// Adds `draft`, built and dated `at`, to the mailbox `drafts`, answering its id.
    fn add_dated(&mut self, draft: &Draft, at: Timestamp, drafts: &str) -> Result<String> {
        let built = self.build(draft)?;
        let file = temporary(&dated(&built, at)?)?;
        let path = utf8(file.path())?;
        let argv = [
            "message", "add", "-m", drafts, "-f", "seen", "-f", "draft", "--", path,
        ];
        let added: Receipt = self.run(argv)?.decode()?;
        added.id.context("himalaya named no message")
    }

    /// The mail the server holds, soonest first, whichever client asked for it.
    pub fn held_mail(&mut self) -> Result<Vec<HeldMail>> {
        let Some((account, _)) = self.holds_mail()? else {
            return Ok(Vec::new());
        };
        // By time alone: Stalwart 0.15 finds none it holds when asked for the pending ones.
        let now = Timestamp::now().strftime("%Y-%m-%dT%H:%M:%SZ").to_string();
        let submissions = json!({
            "accountId": account, "#ids": back_to("q", "EmailSubmission/query", "/ids"),
            "properties": ["id", "emailId", "sendAt", "undoStatus"],
        });
        let subjects = json!({
            "accountId": account, "properties": ["id", "subject"],
            "#ids": back_to("s", "EmailSubmission/get", "/list/*/emailId"),
        });
        let mut answers = self.call(&json!([
            ["EmailSubmission/query", {"accountId": account, "filter": {"after": now}}, "q"],
            ["EmailSubmission/get", submissions, "s"],
            ["Email/get", subjects, "e"],
        ]))?;
        let subjects: Found<Subject> = answers.take("e")?;
        let pending: Found<Submission> = answers.take("s")?;
        Ok(still_held(pending.list, subjects.list))
    }

    /// Takes a message back from the server and puts it in Drafts, answering where it is, or
    /// `None` when it was deleted meanwhile. Fails when it has gone out.
    pub fn release(&mut self, mail: &HeldMail) -> Result<Option<MessageRef>> {
        let (account, _) = self.holds_mail()?.context("the server holds no mail")?;
        if let Err(why) = self.cancel(&account, &mail.submission)? {
            bail!("too late, it may have gone out ({why})");
        }
        let moved = self.move_to_drafts(&account, &mail.message);
        moved.context("it won't be sent, but it is still in Sent")
    }

    /// Cancels a submission, answering why not when the server won't.
    fn cancel(&mut self, account: &str, submission: &str) -> Result<Result<(), String>> {
        let set = json!({
            "accountId": account,
            "update": {submission: {"undoStatus": "canceled"}},
        });
        let mut answers = self.call(&json!([["EmailSubmission/set", set, "c"]]))?;
        let canceled: Value = answers.take("c")?;
        if canceled["updated"].get(submission).is_some() {
            return Ok(Ok(()));
        }
        Ok(Err(reason(&canceled["notUpdated"][submission]).to_owned()))
    }

    /// Makes `message` a draft again, answering where it is, or `None` when it is gone. It takes a
    /// request of its own, as only a cancellation that succeeded may be followed by it.
    fn move_to_drafts(&mut self, account: &str, message: &str) -> Result<Option<MessageRef>> {
        let mailboxes = self.list_mailboxes()?;
        let drafts = in_role(&mailboxes, Role::Drafts).context("no Drafts mailbox")?;
        let as_draft = json!({"mailboxIds": {drafts: true}, "keywords/$draft": true});
        let set = json!({"accountId": account, "update": {message: as_draft}});
        let mut answers = self.call(&json!([["Email/set", set, "m"]]))?;
        let moved: Value = answers.take("m")?;
        let refused = &moved["notUpdated"][message];
        if !refused.is_null() && refused["type"] != "notFound" {
            bail!("the server refused: {}", reason(refused));
        }
        Ok(refused.is_null().then(|| MessageRef {
            mailbox: drafts.to_owned(),
            id: message.to_owned(),
        }))
    }

    /// The account to hold mail in, and for how many seconds at most; `None` when the server can't.
    fn holds_mail(&mut self) -> Result<Option<(String, i64)>> {
        if !matches!(self.storage(), Ok(Some(Backend::Jmap))) {
            return Ok(None);
        }
        if self.session.jmap.is_none() {
            self.open_jmap()?;
        }
        let (_, client) = self.session.jmap.as_ref().context("no JMAP session")?;
        let session = client.session().context("no JMAP session")?;
        let Ok(account) = session.account_for(SUBMISSION) else {
            return Ok(None);
        };
        let offered = session.accounts.get(account);
        let offered = offered.and_then(|account| account.account_capabilities.get(SUBMISSION));
        let longest = offered.and_then(|offered| offered["maxDelayedSend"].as_i64());
        let longest = longest.filter(|&longest| longest > 0);
        Ok(longest.map(|longest| (account.to_owned(), longest)))
    }

    /// Submits `message` to be sent at `at`, moving it from Drafts to Sent, and answers the
    /// submission's id.
    fn submit_held(&mut self, route: &Route, message: &str, at: Timestamp) -> Result<String> {
        let account = route.account.as_str();
        let (identity, from, recipients) = self.routed(account, message)?;
        // The server's clock counts, so it is told how long rather than when.
        let seconds = (at.as_second() - Timestamp::now().as_second()).max(1);
        let sender = json!({"email": from, "parameters": {"HOLDFOR": seconds.to_string()}});
        let submission = json!({
            "identityId": identity, "emailId": message,
            "envelope": {"mailFrom": sender, "rcptTo": recipients},
        });
        let set = json!({
            "accountId": account,
            "create": {"held": submission},
            "onSuccessUpdateEmail": {"#held": route.as_sent()},
        });
        let mut answers = self.call(&json!([["EmailSubmission/set", set, "h"]]))?;
        let submitted: Value = answers.take("h")?;
        let id = submitted["created"]["held"]["id"].as_str();
        id.map(str::to_owned).with_context(|| {
            let why = reason(&submitted["notCreated"]["held"]);
            format!("the server won't hold the message: {why}")
        })
    }

    /// The identity `message` goes out as, that identity's address, and its recipients, as the
    /// server read them. A delay has to be given with the sender, and then the recipients too.
    fn routed(&mut self, account: &str, message: &str) -> Result<(String, String, Vec<Value>)> {
        let mut answers = self.call(&json!([
            ["Identity/get", {"accountId": account}, "i"],
            ["Email/get", {
                "accountId": account, "ids": [message],
                "properties": ["from", "to", "cc", "bcc"],
            }, "e"],
        ]))?;
        let identities: Found<Identity> = answers.take("i")?;
        let mut envelopes: Found<Envelope> = answers.take("e")?;
        let envelope = envelopes.list.pop().context("the message is gone")?;
        let from = envelope.from.into_iter().flatten().next();
        let from = from.map_or_default(|from| from.email);
        let mut identities = identities.list;
        let own = identities
            .iter()
            .position(|identity| identity.email.eq_ignore_ascii_case(&from));
        if identities.is_empty() {
            bail!("the server knows no identity to send as");
        }
        let identity = identities.swap_remove(own.unwrap_or(0));
        let lists = [envelope.to, envelope.cc, envelope.bcc];
        let recipients = lists.into_iter().flatten().flatten();
        let recipients = recipients.map(|to| json!({"email": to.email}));
        Ok((identity.id, identity.email, recipients.collect()))
    }

    /// Makes method calls and answers what each said.
    fn call(&mut self, calls: &Value) -> Result<Said> {
        let request = json!({
            "using": ["urn:ietf:params:jmap:core", "urn:ietf:params:jmap:mail", SUBMISSION],
            "methodCalls": calls,
        });
        let request = request.to_string();
        let answer: Answer = self.run(["jmap", "request", "--", &request])?.decode()?;
        Ok(Said(answer.response.method_responses))
    }
}

/// The id of the mailbox with `role`.
fn in_role(mailboxes: &[Mailbox], role: Role) -> Option<&str> {
    let found = mailboxes.iter().find(|mailbox| mailbox.role() == role);
    found.map(|mailbox| mailbox.id.as_str())
}

/// The submissions still to go out, with what they are about, soonest first. A server may call one
/// pending while it retries delivery, when it is too late to take it back.
fn still_held(submissions: Vec<Submission>, subjects: Vec<Subject>) -> Vec<HeldMail> {
    let mut subjects: HashMap<_, _> = subjects
        .into_iter()
        .map(|message| (message.id, message.subject.unwrap_or_default()))
        .collect();
    let now = Timestamp::now();
    let coming = submissions
        .into_iter()
        .filter(|sent| sent.undo_status == "pending" && sent.send_at > now);
    let mut held: Vec<_> = coming
        .map(|sent| HeldMail {
            subject: subjects.remove(&sent.email_id).unwrap_or_default(),
            submission: sent.id,
            message: sent.email_id,
            send_at: sent.send_at,
        })
        .collect();
    held.sort_by_key(|mail| mail.send_at);
    held
}

/// `built` dated `at`, when it goes out. Mail programs sort by this date, so the day it was written
/// would bury it.
fn dated(built: &[u8], at: Timestamp) -> Result<Vec<u8>> {
    let date =
        rfc2822::to_string(&at.to_zoned_datetime(TimeZone::system())).context("write the date")?;
    let mut lines = built.split_inclusive(|&byte| byte == b'\n');
    let mut start = 0;
    let old = lines
        .by_ref()
        .take_while(|line| !line.trim_ascii().is_empty())
        .find_map(|line| {
            let at = start;
            start += line.len();
            let is_date = line.get(..5)?.eq_ignore_ascii_case(b"date:");
            is_date.then_some(at..at + line.len())
        });
    let old = old.context("himalaya built a message without a date")?;
    let date = format!("Date: {date}\r\n");
    Ok([&built[..old.start], date.as_bytes(), &built[old.end..]].concat())
}

#[cfg(test)]
mod tests {
    use std::io::ErrorKind;

    use jiff::SignedDuration;

    use super::*;
    use crate::mail::jmap_server::{JmapServer, Keeps};
    use crate::mail::{ComposeKind, Reach};

    /// A server that takes a message to hold.
    #[expect(clippy::too_many_lines, reason = "one answer per method")]
    fn holding(method: &str, arguments: &Value) -> Value {
        match method {
            "Mailbox/get" => mailboxes(),
            "Email/import" => json!({"accountId": "A", "newState": "2",
                "created": arguments["emails"].as_object().map(|emails| {
                    let made = json!({"id": "M", "blobId": "B", "threadId": "T", "size": 1});
                    emails.keys().map(|key| (key.clone(), made.clone())).collect::<serde_json::Map<_, _>>()
                }),
            }),
            "Email/get" => json!({"accountId": "A", "state": "1", "notFound": [], "list": [{
                "id": "M", "subject": "Lunch",
                "from": [{"email": "rae@x.test"}], "to": [{"email": "ada@x.test"}],
            }]}),
            "Email/set" => json!({"updated": {"M": null}, "destroyed": ["M"]}),
            "Identity/get" => json!({"list": [
                {"id": "other", "email": "news@x.test"}, {"id": "own", "email": "Rae@x.test"},
            ]}),
            "EmailSubmission/set" => json!({
                "created": {"held": {"id": arguments["create"]["held"]["identityId"]}},
                "updated": arguments["update"],
            }),
            "EmailSubmission/get" if arguments["ids"][0] == "own" => json!({"list": [
                submission("own", "M", "2099-01-02T03:04:05Z", "pending"),
            ]}),
            "EmailSubmission/get" => json!({"list": [
                submission("S", "M", "2099-01-02T03:04:05Z", "pending"),
                submission("gone", "X", "2099-01-02T03:04:05Z", "canceled"),
                submission("sent", "Y", "2020-01-02T03:04:05Z", "pending"),
            ]}),
            _ => json!({}),
        }
    }

    /// A server that takes a message but refuses to hold it, and to give one back.
    fn refusing(method: &str, arguments: &Value) -> Value {
        let no = json!({"type": "forbiddenToSend", "description": "not today"});
        match method {
            "EmailSubmission/set" => json!({
                "notCreated": {"held": no}, "notUpdated": {"S": {"type": "cannotUnsend"}},
            }),
            "EmailSubmission/get" => json!({"list": []}),
            _ => holding(method, arguments),
        }
    }

    /// A submission as servers list it.
    fn submission(id: &str, message: &str, at: &str, status: &str) -> Value {
        json!({"id": id, "emailId": message, "sendAt": at, "undoStatus": status})
    }

    /// Drafts and Sent.
    fn mailboxes() -> Value {
        let mailbox = |id, role| {
            json!({
                "id": id, "name": role, "role": role, "sortOrder": 1, "isSubscribed": true,
                "totalEmails": 0, "unreadEmails": 0, "totalThreads": 0, "unreadThreads": 0,
                "myRights": {
                    "mayReadItems": true, "mayAddItems": true, "mayRemoveItems": true,
                    "maySetSeen": true, "maySetKeywords": true, "mayCreateChild": true,
                    "mayRename": true, "mayDelete": true, "maySubmit": true,
                },
            })
        };
        json!({"accountId": "A", "state": "1", "notFound": [],
            "list": [mailbox("D", "drafts"), mailbox("E", "sent")]})
    }

    /// A draft to Ada, held by the server `client` talks to until `hours` from now.
    fn hold(client: &mut MailClient, hours: i64) -> Result<Hold> {
        let template = client.template(&ComposeKind::New, None)?;
        let mut draft = Draft::from_template(ComposeKind::New, template);
        draft.to = vec!["ada@x.test".to_owned()];
        client.hold(&draft, Timestamp::now() + SignedDuration::from_hours(hours))
    }

    /// The way through the test server.
    fn route() -> Route {
        Route {
            account: "A".to_owned(),
            drafts: "D".to_owned(),
            sent: "E".to_owned(),
        }
    }

    /// A server that takes a message, ignores its delay and has sent it by the time it is asked.
    fn sending(method: &str, arguments: &Value) -> Value {
        match method {
            "EmailSubmission/get" => json!({"list": [
                submission("own", "M", "2020-01-02T03:04:05Z", "final"),
            ]}),
            _ => holding(method, arguments),
        }
    }

    /// A server that ignores the delay but can still stop the message.
    fn hurrying(method: &str, arguments: &Value) -> Value {
        match method {
            "EmailSubmission/get" => json!({"list": [
                submission("own", "M", "2020-01-02T03:04:05Z", "pending"),
            ]}),
            _ => holding(method, arguments),
        }
    }

    /// A server that ignores the delay, calls the message pending, and won't stop it.
    fn unstoppable(method: &str, arguments: &Value) -> Value {
        match method {
            "EmailSubmission/set" if arguments["update"].is_object() => refusing(method, arguments),
            _ => hurrying(method, arguments),
        }
    }

    /// A server that sent a message, forgot the submission and moved the message to Sent.
    fn forgetful(method: &str, arguments: &Value) -> Value {
        match method {
            "EmailSubmission/get" => json!({"list": []}),
            "Email/get" => json!({"list": [{"id": "M", "mailboxIds": {"E": true}}]}),
            _ => holding(method, arguments),
        }
    }

    /// The message `M` as the server holds it.
    fn held() -> HeldMail {
        HeldMail {
            submission: "S".to_owned(),
            message: "M".to_owned(),
            subject: "Lunch".to_owned(),
            send_at: "2099-01-02T03:04:05Z".parse().expect("a time"),
        }
    }

    #[test]
    fn a_message_is_held_as_the_sender_it_is_from() {
        let server = JmapServer::start(Keeps::Open, holding);

        let mail = hold(&mut server.client(), 3).expect("an answer");

        // The server names the submission after the identity it was given.
        let Hold::Held(mail) = mail else {
            panic!("{mail:?}");
        };
        assert_eq!(mail.submission, "own");
        assert_eq!(mail.send_at, held().send_at);
        assert_eq!(server.called("EmailSubmission/set"), 1);
    }

    #[test]
    fn a_time_too_far_ahead_leaves_nothing_behind() {
        let server = JmapServer::start(Keeps::Open, holding);

        let mail = hold(&mut server.client(), 48).expect("an answer");

        assert_eq!(mail, Hold::Kept);
        assert_eq!(server.called("Email/import"), 0);
    }

    #[test]
    fn a_refused_message_is_deleted_again() {
        let server = JmapServer::start(Keeps::Open, refusing);

        let error = hold(&mut server.client(), 3).expect_err("a refusal");

        assert_eq!(Reach::of(&error), Reach::Refused);
        assert!(format!("{error:#}").contains("not today"), "{error:#}");
        assert_eq!(server.called("Email/set"), 1);
    }

    #[test]
    fn a_message_held_though_the_answer_was_lost_counts_as_held() {
        let server = JmapServer::start(Keeps::Open, holding);
        let lost = || std::io::Error::from(ErrorKind::ConnectionReset).into();

        let known = server.client().recorded_after_all(&route(), "M", lost());
        let unknown = server
            .client()
            .recorded_after_all(&route(), "other", lost());

        assert_eq!(known.expect("an answer").expect("held").id, "S");
        assert_eq!(Reach::of(&unknown.expect_err("not held")), Reach::Refused);
        assert_eq!(server.called("Email/set"), 1);
    }

    #[test]
    fn a_message_sent_at_once_is_not_said_to_be_held() {
        for answer in [sending, unstoppable] {
            let server = JmapServer::start(Keeps::Open, answer);

            let hold = hold(&mut server.client(), 3).expect("an answer");

            assert_eq!(hold, Hold::SentNow);
            assert_eq!(server.called("Email/set"), 0);
        }
    }

    #[test]
    fn a_message_about_to_go_too_early_is_stopped_and_deleted() {
        let server = JmapServer::start(Keeps::Open, hurrying);

        let hold = hold(&mut server.client(), 3).expect("an answer");

        assert_eq!(hold, Hold::Kept);
        assert_eq!(server.called("EmailSubmission/set"), 2);
        assert_eq!(server.called("Email/set"), 1);
    }

    #[test]
    fn a_server_that_ignored_a_delay_is_not_asked_again() {
        let server = JmapServer::start(Keeps::Open, sending);
        let mut client = server.client();
        hold(&mut client, 3).expect("an answer");

        let again = hold(&mut client, 3).expect("an answer");

        assert_eq!(again, Hold::Kept);
        assert_eq!(server.called("EmailSubmission/set"), 1);
    }

    #[test]
    fn a_message_that_left_drafts_is_never_deleted_as_unsent() {
        let server = JmapServer::start(Keeps::Open, forgetful);
        let lost = std::io::Error::from(ErrorKind::ConnectionReset).into();

        let recorded = server.client().recorded_after_all(&route(), "M", lost);

        assert!(recorded.expect("an answer").is_none());
        assert_eq!(server.called("Email/set"), 0);
    }

    #[test]
    fn only_what_can_still_be_taken_back_is_listed() {
        let server = JmapServer::start(Keeps::Open, holding);

        let listed = server.client().held_mail().expect("a list");

        assert_eq!(listed, [held()]);
    }

    #[test]
    fn a_message_taken_back_is_a_draft_again() {
        let server = JmapServer::start(Keeps::Open, holding);

        let draft = server.client().release(&held()).expect("taken back");

        assert_eq!(draft.expect("a draft").mailbox, "D");
    }

    #[test]
    fn a_message_that_went_out_stays_in_sent() {
        let server = JmapServer::start(Keeps::Open, refusing);

        let error = server.client().release(&held()).expect_err("too late");

        assert!(format!("{error:#}").contains("too late"), "{error:#}");
        assert_eq!(server.called("Email/set"), 0);
    }

    #[test]
    fn only_the_date_of_the_head_changes() {
        let at = Timestamp::UNIX_EPOCH;
        let built = b"Subject: Hi\r\ndate: now\r\nTo: a@x\r\n\r\nDate: in the text\r\n";

        let dated = dated(built, at).expect("dated");
        let text = String::from_utf8(dated).expect("text");

        assert!(text.starts_with("Subject: Hi\r\nDate: "), "{text}");
        assert!(
            text.ends_with("\r\nTo: a@x\r\n\r\nDate: in the text\r\n"),
            "{text}"
        );
        assert!(!text.contains("date: now"), "{text}");
    }

    #[test]
    fn a_line_of_the_text_is_no_date() {
        let without = dated(
            b"To: a@x\r\n\r\nDate: in the text\r\n",
            Timestamp::UNIX_EPOCH,
        );
        assert!(without.is_err());
    }
}
