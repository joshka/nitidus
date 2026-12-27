//! Whether the server really holds a message, by what it says it will do with it.
//!
//! A server may offer to delay mail, take a message with a delay, and send it at once. RFC 8621
//! section 7 has it say so: `sendAt` is when the message goes out, which is the time it was handed
//! over when the delay wasn't used.

use anyhow::{Context as _, Error, Result, bail};
use jiff::{SignedDuration, Timestamp};
use serde_json::{Value, json};

use super::super::jmap::{Found, back_to};
use super::wire::Submission;
use super::{HeldMail, Hold, Route};
use crate::mail::{MailClient, Reach};

/// How much earlier than asked a message may go out, as clocks differ.
const EARLY: SignedDuration = SignedDuration::from_secs(60);

impl MailClient {
    /// The submission `id` as the server recorded it, or `None` when it has forgotten it, which it
    /// may only once the message went out. A failure counts as a lost connection: the server took
    /// the message, so it must not be sent from here as well.
    pub(super) fn recorded(&mut self, account: &str, id: &str) -> Result<Option<Submission>> {
        let get = json!([[
            "EmailSubmission/get",
            submissions(account, "ids", &json!([id])),
            "s"
        ]]);
        let Ok(found) = self.submissions(&get) else {
            bail!("the server stopped responding before it said when the message goes out");
        };
        Ok(found.into_iter().find(|submission| submission.id == id))
    }

    /// The submission of `message` when submitting it failed with `error`: the server may have
    /// taken the message and lost only the answer. `None` when it has sent the message and
    /// forgotten the submission. When it took nothing, the message is deleted again, and the
    /// failure counts as a refusal.
    pub(super) fn recorded_after_all(
        &mut self,
        route: &Route,
        message: &str,
        error: Error,
    ) -> Result<Option<Submission>> {
        let refused = Reach::of(&error) == Reach::Refused;
        if !refused {
            self.hang_up();
        }
        let (found, left) = match self.traces(route, message) {
            Ok(traces) => traces,
            Err(unknown) => return Err(if refused { unknown } else { error }),
        };
        if found.is_some() || left {
            return Ok(found);
        }
        // It went nowhere, so all it could still do is look like a draft nobody wrote.
        self.delete_unsent(message)?;
        if refused {
            return Err(error);
        }
        bail!("the server doesn't hold the message, as it stopped answering")
    }

    /// What submitting `message` left: its submission, and whether it moved out of Drafts, which
    /// only a submission that succeeded does.
    fn traces(&mut self, route: &Route, message: &str) -> Result<(Option<Submission>, bool)> {
        let account = route.account.as_str();
        let found = back_to("q", "EmailSubmission/query", "/ids");
        let filter = json!({"emailIds": [message]});
        let found = self.submissions(&json!([
            ["EmailSubmission/query", {"accountId": account, "filter": filter}, "q"],
            ["EmailSubmission/get", submissions(account, "#ids", &found), "s"],
        ]))?;
        let get = json!({"accountId": account, "ids": [message], "properties": ["mailboxIds"]});
        let mut answers = self.ask(&json!([["Email/get", get, "e"]]))?;
        let messages: Found<Value> = answers.take("e")?;
        let mailboxes = messages.list.first().map(|found| &found["mailboxIds"]);
        let left = mailboxes.is_some_and(|ids| ids.is_object() && ids.get(&route.drafts).is_none());
        let found = found.into_iter().find(|sent| sent.email_id == message);
        Ok((found, left))
    }

    /// What `calls` find, answered to the call named `s`.
    fn submissions(&mut self, calls: &Value) -> Result<Vec<Submission>> {
        let found: Found<Submission> = self.ask(calls)?.take("s")?;
        Ok(found.list)
    }

    /// Whether `message`, wanted out at `at`, is held, going by its `submission`. One that would go
    /// out too early is stopped if it still can be.
    pub(super) fn judge(
        &mut self,
        account: &str,
        message: &str,
        subject: &str,
        submission: Option<Submission>,
        at: Timestamp,
    ) -> Result<Hold> {
        let Some(submission) = submission else {
            return Ok(Hold::SentNow);
        };
        let stopped = match submission.undo_status.as_str() {
            "pending" if submission.send_at >= at - EARLY => {
                return Ok(Hold::Held(HeldMail {
                    submission: submission.id,
                    message: message.to_owned(),
                    subject: subject.to_owned(),
                    send_at: submission.send_at,
                }));
            }
            "pending" => {
                let Ok(canceled) = self.cancel(account, &submission.id) else {
                    bail!("the server stopped responding while stopping the message");
                };
                canceled.is_ok()
            }
            status => status == "canceled",
        };
        if !stopped {
            return Ok(Hold::SentNow);
        }
        self.delete_unsent(message)?;
        Ok(Hold::Kept)
    }

    /// Deletes the server's copy of a message that won't be sent from there.
    fn delete_unsent(&mut self, message: &str) -> Result<()> {
        let deleted = self.run(["jmap", "email", "delete", "--", message]);
        deleted.context("delete the copy that wasn't sent")?;
        Ok(())
    }
}

/// Asks for submissions, by the ids in `ids`.
fn submissions(account: &str, key: &str, ids: &Value) -> Value {
    json!({
        "accountId": account, key: ids,
        "properties": ["id", "emailId", "sendAt", "undoStatus"],
    })
}
