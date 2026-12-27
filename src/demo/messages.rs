//! The demo's mail, as data: who sent what, when, and with which flags.

/// One fake message.
pub struct Fake {
    /// Which account holds it.
    pub account: Account,

    /// The Maildir folder holding it, `""` for the inbox.
    pub folder: &'static str,

    /// A `Message-ID` local part, so replies can point at it.
    pub id: Option<&'static str>,

    /// The local part of the `Message-ID` this replies to.
    pub reply_to: Option<&'static str>,

    /// The sender's name and address.
    pub from: (&'static str, &'static str),

    /// The subject.
    pub subject: &'static str,

    /// How long ago it was sent.
    pub hours_ago: i64,

    /// Maildir flag letters, sorted (`S` seen, `F` flagged, `D` draft).
    pub flags: &'static str,

    /// Whether the body is HTML rather than plain text.
    pub html: bool,

    /// What its `List-Unsubscribe` header offers.
    pub unsubscribe: Option<&'static str>,

    /// The name of a PDF attached to it.
    pub attachment: Option<&'static str>,

    /// The event it invites to.
    pub event: Option<Event>,

    /// The body.
    pub body: &'static str,
}

/// An event of an hour on the Friday to come.
pub struct Event {
    /// What it is called.
    pub title: &'static str,

    /// Where it is.
    pub place: &'static str,

    /// The hour it begins.
    pub hour: i8,

    /// Who holds it.
    pub organizer: (&'static str, &'static str),
}

/// The demo's accounts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Account {
    /// The default account, `demo`.
    Personal,

    /// A second account to switch to, `work`.
    Work,
}

impl Fake {
    /// An unread plain-text inbox message in the personal account.
    pub const DEFAULT: Self = Self {
        account: Account::Personal,
        folder: "",
        id: None,
        reply_to: None,
        from: ("", ""),
        subject: "",
        hours_ago: 0,
        flags: "",
        html: false,
        unsubscribe: None,
        attachment: None,
        event: None,
        body: "",
    };
}

/// The sender of mail the demo account wrote itself.
const ME: (&str, &str) = super::ME;

/// The demo's messages, in the order they are written.
pub const MESSAGES: &[Fake] = &[
    Fake {
        from: ("Ada Lovelace", "ada@analytical.test"),
        subject: "Notes on the engine's loop construct",
        hours_ago: 1,
        body: "Hi Rae,\n\nI've been sketching how the engine might repeat a sequence of operations\nwithout re-punching the cards. Attached are my notes - would love your eyes on\nsection G before Thursday.\n\nThe short version: a loop is just a jump backwards with a counter, but the\ncounter has to live somewhere the mill can see it.\n\n> Do we need a new card type for this?\n\nI don't think so. The variable cards can carry it.\n\nAda",
        ..Fake::DEFAULT
    },
    Fake {
        from: ("GitHub", "noreply@github.test"),
        subject: "[ratatui/ratatui] Release v0.30.2",
        hours_ago: 3,
        flags: "S",
        body: "ratatui v0.30.2 has been released.\n\n## Fixes\n\n- fix(table): column spacing when highlight symbol is wider than one cell\n- fix(buffer): diff no longer emits redundant cursor moves\n\n## Docs\n\n- Many small doc improvements\n\nView it on GitHub: https://github.com/ratatui/ratatui/releases",
        ..Fake::DEFAULT
    },
    Fake {
        from: ("Grace Hopper", "grace@cobol.test"),
        subject: "Re: Compiler meeting moved to 3pm",
        hours_ago: 5,
        body: "Works for me. I'll bring the nanoseconds.\n\n-- \nGrace",
        ..Fake::DEFAULT
    },
    Fake {
        from: ("Linus Field", "linus@field.test"),
        subject: "Weekend hike?",
        hours_ago: 9,
        flags: "F",
        body: "Thinking of doing the ridge trail on Saturday if the weather holds.\nForecast says clear until about 4pm. You in?\n\nBring the good snacks this time.",
        ..Fake::DEFAULT
    },
    Fake {
        from: ("Ferris", "ferris@crab.test"),
        subject: "Your crate was mentioned in This Week in Rust",
        hours_ago: 26,
        flags: "S",
        body: "Congrats! Your crate `nitidus` was featured in This Week in Rust #742.\n\nKeep on crabbing 🦀",
        ..Fake::DEFAULT
    },
    Fake {
        from: ("Margaret Hamilton", "margaret@apollo.test"),
        subject: "Priority display review",
        hours_ago: 30,
        flags: "FS",
        body: "Rae,\n\nThe priority displays worked exactly as designed during the sim. When the\nexecutive overflowed, it shed the low-priority jobs and kept the landing\nguidance running. That's the behaviour we want to document.\n\nCan you write up the restart path? Keep it short; the astronauts need to\nread it in under a minute.\n\nMargaret",
        ..Fake::DEFAULT
    },
    Fake {
        from: ("Calendar", "calendar@nitidus.test"),
        subject: "Invitation: Design review @ Fri 10:00",
        hours_ago: 33,
        flags: "S",
        event: Some(Event {
            title: "Design review",
            place: "Room 4 / video",
            hour: 10,
            organizer: ("Grace Hopper", "grace@cobol.test"),
        }),
        body: "You have been invited to: Design review\nWhen: Friday 10:00 - 11:00\nWhere: Room 4 / video\n\nAgenda:\n  1. Sidebar density\n  2. Reader typography\n  3. Keybinding audit",
        ..Fake::DEFAULT
    },
    Fake {
        from: ("Brian Kernighan", "bwk@bell.test"),
        subject: "Why is the pointer syntax like that?",
        hours_ago: 70,
        flags: "S",
        id: Some("ptr-1"),
        body: "Every new C programmer asks me why `int *p` and not `int* p`.\nDennis, care to settle it once and for all?",
        ..Fake::DEFAULT
    },
    Fake {
        from: ("Ken Thompson", "ken@bell.test"),
        subject: "Re: Why is the pointer syntax like that?",
        hours_ago: 60,
        flags: "S",
        id: Some("ptr-2"),
        reply_to: Some("ptr-1"),
        body: "> Dennis, care to settle it once and for all?\n\nHe will. He always does.",
        ..Fake::DEFAULT
    },
    Fake {
        from: ("Dennis Ritchie", "dmr@bell.test"),
        subject: "Re: Re: Why is the pointer syntax like that?",
        hours_ago: 50,
        flags: "S",
        id: Some("ptr-3"),
        reply_to: Some("ptr-2"),
        body: "Declaration mirrors use. If you read the declaration the way you'd use the\nvariable in an expression, it falls out.\n\n> > Why not put the * with the type?\n> Because then int* a, b; lies to you.\n\nExactly.",
        ..Fake::DEFAULT
    },
    Fake {
        from: ("Barbara Liskov", "barbara@clu.test"),
        subject: "Substitutability, one more time",
        hours_ago: 75,
        body: "A subtype should be usable anywhere its supertype is, without surprising the\ncaller. If your Square breaks Rectangle's setWidth contract, it isn't a\nsubtype, whatever the class hierarchy says.",
        ..Fake::DEFAULT
    },
    Fake {
        from: ("Ken Thompson", "ken@bell.test"),
        subject: "Trusting trust",
        hours_ago: 100,
        flags: "S",
        body: "You can't trust code that you did not totally create yourself.\nEspecially code from companies that employ people like me.",
        ..Fake::DEFAULT
    },
    Fake {
        from: ("Hedy Lamarr", "hedy@spread.test"),
        subject: "Frequency hopping patent draft",
        hours_ago: 130,
        flags: "S",
        body: "Draft attached. The piano-roll synchronisation section needs a diagram.",
        ..Fake::DEFAULT
    },
    Fake {
        from: ("Alan Kay", "alan@parc.test"),
        subject: "The best way to predict the future",
        hours_ago: 160,
        flags: "S",
        body: "...is to invent it. Slides from Tuesday attached-ish (I forgot to attach them).",
        ..Fake::DEFAULT
    },
    Fake {
        from: ("Joan Clarke", "joan@hut8.test"),
        subject: "Crossword results",
        hours_ago: 200,
        flags: "S",
        body: "You finished in under 12 minutes. We'd like to talk to you about a job.",
        ..Fake::DEFAULT
    },
    Fake {
        from: ("Radia Perlman", "radia@stp.test"),
        subject: "An Algorhyme",
        hours_ago: 260,
        flags: "S",
        body: "I think that I shall never see\nA graph more lovely than a tree.\nA tree whose crucial property\nIs loop-free connectivity.",
        ..Fake::DEFAULT
    },
    Fake {
        from: ("Bank of Examples", "statements@bank.test"),
        subject: "Your October statement is ready",
        hours_ago: 700,
        flags: "S",
        folder: "Archive",
        body: "Your statement for October is available. Balance: $1,024.00",
        ..Fake::DEFAULT
    },
    Fake {
        from: ("Ada Lovelace", "ada@analytical.test"),
        subject: "Bernoulli numbers, note G",
        hours_ago: 900,
        flags: "S",
        folder: "Archive",
        body: "Here's the full table for note G. Row 4 had an error; fixed now.",
        ..Fake::DEFAULT
    },
    Fake {
        from: ME,
        subject: "Re: Compiler meeting moved to 3pm",
        hours_ago: 6,
        flags: "S",
        folder: "Sent",
        body: "Sounds good, see you at 3.",
        ..Fake::DEFAULT
    },
    Fake {
        from: ME,
        subject: "Restart path write-up (draft)",
        hours_ago: 20,
        flags: "DS",
        folder: "Drafts",
        body: "1. Executive overflow detected\n2. Shed low-priority jobs\n3. ...",
        ..Fake::DEFAULT
    },
    Fake {
        from: ("Prize Committee", "winner@totally-legit.test"),
        subject: "You have WON!!!",
        hours_ago: 48,
        flags: "S",
        folder: "Spam",
        body: "Click here to claim.",
        ..Fake::DEFAULT
    },
    Fake {
        from: ("Build Bot", "ci@work.test"),
        subject: "Nightly build passed",
        hours_ago: 2,
        account: Account::Work,
        body: "All 1,204 tests passed on main.",
        ..Fake::DEFAULT
    },
    Fake {
        from: ("Priya Shah", "priya@work.test"),
        subject: "1:1 notes",
        hours_ago: 20,
        flags: "S",
        account: Account::Work,
        body: "Notes from today are in the doc. Next week: roadmap.",
        ..Fake::DEFAULT
    },
    Fake {
        from: ("IT Desk", "it@work.test"),
        subject: "Laptop refresh",
        hours_ago: 90,
        flags: "S",
        account: Account::Work,
        body: "Your new laptop is ready for pickup.",
        ..Fake::DEFAULT
    },
    Fake {
        from: ("Priya Shah", "notifications@github.test"),
        subject: "[orchard/api] Retry failed webhooks with backoff (PR #482)",
        hours_ago: 1,
        id: Some("wh-1"),
        account: Account::Work,
        body: "@rae this is ready for another look. I moved the backoff into the queue, so a\nrestart no longer loses the retry count.\n\nTwo questions inline.\n\n-- \nReply to this email directly or view it on GitHub:\nhttps://github.test/orchard/api/pull/482\nUnsubscribe: https://github.test/notifications/unsubscribe/482",
        ..Fake::DEFAULT
    },
    Fake {
        from: ("github-actions[bot]", "notifications@github.test"),
        subject: "[orchard/api] Run failed: CI - main (a1b2c3d)",
        hours_ago: 1,
        account: Account::Work,
        body: "[orchard/api] CI workflow run\n\nRepository: orchard/api\nWorkflow: CI\nDuration: 3 minutes and 12.0 seconds\n\nView results: https://github.test/orchard/api/actions/runs/452957\n\nJobs:\n  * test (linux) succeeded\n  * test (macos) failed (2 annotations)\n\n-- \nManage your notifications: https://github.test/settings/notifications",
        ..Fake::DEFAULT
    },
    Fake {
        from: ("Harbor Login", "no-reply@harbor.test"),
        subject: "Your sign-in code",
        hours_ago: 1,
        account: Account::Work,
        body: "Your verification code is 482913.\n\nIt expires in 10 minutes. If you did not try to sign in, change your\npassword at https://harbor.test/security",
        ..Fake::DEFAULT
    },
    Fake {
        from: ("dependabot[bot]", "notifications@github.test"),
        subject: "[orchard/web] Bump esbuild from 0.24.2 to 0.24.3 (PR #771)",
        hours_ago: 3,
        account: Account::Work,
        body: "Bumps esbuild from 0.24.2 to 0.24.3.\n\n-- \nReply to this email directly or view it on GitHub:\nhttps://github.test/orchard/web/pull/771\nUnsubscribe: https://github.test/notifications/unsubscribe/771",
        ..Fake::DEFAULT
    },
    Fake {
        from: ("dependabot[bot]", "notifications@github.test"),
        subject: "[orchard/web] Bump vite from 6.0.1 to 6.0.3 (PR #772)",
        hours_ago: 3,
        account: Account::Work,
        body: "Bumps vite from 6.0.1 to 6.0.3.\n\n-- \nReply to this email directly or view it on GitHub:\nhttps://github.test/orchard/web/pull/772\nUnsubscribe: https://github.test/notifications/unsubscribe/772",
        ..Fake::DEFAULT
    },
    Fake {
        from: ("github-actions[bot]", "notifications@github.test"),
        subject: "[orchard/web] Run succeeded: CodeQL - main (8e3456d)",
        hours_ago: 4,
        account: Account::Work,
        body: "[orchard/web] CodeQL workflow run\n\nRepository: orchard/web\nWorkflow: CodeQL\nDuration: 3 minutes and 12.0 seconds\n\nView results: https://github.test/orchard/web/actions/runs/712173\n\nJobs:\n  * test (linux) succeeded\n  * test (macos) succeeded\n\n-- \nManage your notifications: https://github.test/settings/notifications",
        ..Fake::DEFAULT
    },
    Fake {
        from: ("Tomas Lind", "notifications@github.test"),
        subject: "Re: [orchard/api] Retry failed webhooks with backoff (PR #482)",
        hours_ago: 5,
        flags: "S",
        reply_to: Some("wh-1"),
        account: Account::Work,
        body: "The jitter looks right to me. One nit on the name: `retry_after` is what the\nrest of the client calls it.\n\n-- \nReply to this email directly or view it on GitHub:\nhttps://github.test/orchard/api/pull/482\nUnsubscribe: https://github.test/notifications/unsubscribe/482",
        ..Fake::DEFAULT
    },
    Fake {
        from: ("github-actions[bot]", "notifications@github.test"),
        subject: "[orchard/api] Run succeeded: CI - main (61cff3a)",
        hours_ago: 6,
        flags: "S",
        account: Account::Work,
        body: "[orchard/api] CI workflow run\n\nRepository: orchard/api\nWorkflow: CI\nDuration: 3 minutes and 12.0 seconds\n\nView results: https://github.test/orchard/api/actions/runs/963642\n\nJobs:\n  * test (linux) succeeded\n  * test (macos) succeeded\n\n-- \nManage your notifications: https://github.test/settings/notifications",
        ..Fake::DEFAULT
    },
    Fake {
        from: ("Parcel Post", "tracking@parcel.test"),
        subject: "Your parcel arrives today",
        hours_ago: 7,
        account: Account::Work,
        body: "Good news! Parcel PX-20931 is out for delivery and should arrive\nbetween 14:00 and 16:00.\n\nTrack it: https://parcel.test/track/PX-20931",
        ..Fake::DEFAULT
    },
    Fake {
        from: ("Mei Tanaka", "notifications@github.test"),
        subject: "[orchard/docs] Install guide skips the config step (Issue #118)",
        hours_ago: 9,
        flags: "F",
        account: Account::Work,
        body: "Following the guide on a clean machine, `orchard up` fails because nothing\nsays to create the config first.\n\n-- \nReply to this email directly or view it on GitHub:\nhttps://github.test/orchard/docs/issues/118\nUnsubscribe: https://github.test/notifications/unsubscribe/118",
        ..Fake::DEFAULT
    },
    Fake {
        from: ("dependabot[bot]", "notifications@github.test"),
        subject: "[orchard/api] Bump openssl from 0.10.68 to 0.10.71 (PR #480)",
        hours_ago: 11,
        account: Account::Work,
        body: "Bumps openssl from 0.10.68 to 0.10.71.\n\n-- \nReply to this email directly or view it on GitHub:\nhttps://github.test/orchard/api/pull/480\nUnsubscribe: https://github.test/notifications/unsubscribe/480",
        ..Fake::DEFAULT
    },
    Fake {
        from: ("github-actions[bot]", "notifications@github.test"),
        subject: "[orchard/docs] Run failed: Link check - main (77aa01b)",
        hours_ago: 12,
        account: Account::Work,
        body: "[orchard/docs] Link check workflow run\n\nRepository: orchard/docs\nWorkflow: Link check\nDuration: 3 minutes and 12.0 seconds\n\nView results: https://github.test/orchard/docs/actions/runs/476891\n\nJobs:\n  * test (linux) succeeded\n  * test (macos) failed (2 annotations)\n\n-- \nManage your notifications: https://github.test/settings/notifications",
        ..Fake::DEFAULT
    },
    Fake {
        from: ("Priya Shah", "priya@work.test"),
        subject: "Launch checklist for 2.4",
        hours_ago: 52,
        id: Some("launch-1"),
        flags: "S",
        account: Account::Work,
        body: "Hi Rae,\n\nThree things are left before 2.4 goes out: the migration guide, the webhook\nretries, and a decision on the date.\n\nCould you take the guide?\n\nPriya",
        ..Fake::DEFAULT
    },
    Fake {
        from: ("Rae Field", "rae@work.test"),
        subject: "Re: Launch checklist for 2.4",
        hours_ago: 50,
        id: Some("launch-2"),
        reply_to: Some("launch-1"),
        flags: "S",
        folder: "Sent",
        account: Account::Work,
        body: "Yes, I'll have a draft of the guide tomorrow.\n\nThe retries need one more review. Tomas, could you look?\n\nOn Tuesday Priya Shah wrote:\n> Three things are left before 2.4 goes out: the migration guide, the webhook\n> retries, and a decision on the date.",
        ..Fake::DEFAULT
    },
    Fake {
        from: ("Tomas Lind", "tomas@work.test"),
        subject: "Re: Launch checklist for 2.4",
        hours_ago: 28,
        id: Some("launch-3"),
        reply_to: Some("launch-2"),
        flags: "S",
        account: Account::Work,
        body: "Reviewed, one naming nit and it's good to go.\n\nOn Tuesday Rae Field wrote:\n> Yes, I'll have a draft of the guide tomorrow.\n>\n> The retries need one more review. Tomas, could you look?",
        ..Fake::DEFAULT
    },
    Fake {
        from: ("Priya Shah", "priya@work.test"),
        subject: "RE: Launch checklist for 2.4",
        hours_ago: 10,
        reply_to: Some("launch-3"),
        account: Account::Work,
        body: "Then let's ship on Thursday. Rae, please send me the guide when it's ready and\nI'll line up the announcement.\n\nOn Wednesday Tomas Lind wrote:\n> Reviewed, one naming nit and it's good to go.",
        ..Fake::DEFAULT
    },
    Fake {
        id: Some("digest-41"),
        from: ("Terminal Digest", "hello@digest.test"),
        subject: "Terminal Digest 41: small tools, big wins",
        hours_ago: 14,
        flags: "S",
        account: Account::Work,
        html: true,
        unsubscribe: Some("<mailto:leave@digest.test?subject=Leave%20the%20digest>"),
        body: DIGEST,
        ..Fake::DEFAULT
    },
    Fake {
        from: ("github-actions[bot]", "notifications@github.test"),
        subject: "[orchard/web] Run succeeded: CI - main (0c9d2e1)",
        hours_ago: 26,
        flags: "S",
        account: Account::Work,
        body: "[orchard/web] CI workflow run\n\nRepository: orchard/web\nWorkflow: CI\nDuration: 3 minutes and 12.0 seconds\n\nView results: https://github.test/orchard/web/actions/runs/726721\n\nJobs:\n  * test (linux) succeeded\n  * test (macos) succeeded\n\n-- \nManage your notifications: https://github.test/settings/notifications",
        ..Fake::DEFAULT
    },
    Fake {
        from: ("dependabot[bot]", "notifications@github.test"),
        subject: "[orchard/docs] Bump mdbook from 0.4.43 to 0.4.44 (PR #119)",
        hours_ago: 27,
        flags: "S",
        account: Account::Work,
        body: "Bumps mdbook from 0.4.43 to 0.4.44.\n\n-- \nReply to this email directly or view it on GitHub:\nhttps://github.test/orchard/docs/pull/119\nUnsubscribe: https://github.test/notifications/unsubscribe/119",
        ..Fake::DEFAULT
    },
    Fake {
        from: ("Cloud Billing", "billing@cloud.test"),
        subject: "Invoice INV-3391 for December",
        hours_ago: 30,
        flags: "S",
        attachment: Some("INV-3391.pdf"),
        account: Account::Work,
        body: "Amount due: $212.40 on 2 January.\n\nView the invoice: https://cloud.test/billing/INV-3391",
        ..Fake::DEFAULT
    },
    Fake {
        from: ("github-actions[bot]", "notifications@github.test"),
        subject: "[orchard/api] Run failed: Nightly fuzz - main (5be1907)",
        hours_ago: 31,
        flags: "S",
        account: Account::Work,
        body: "[orchard/api] Nightly fuzz workflow run\n\nRepository: orchard/api\nWorkflow: Nightly fuzz\nDuration: 3 minutes and 12.0 seconds\n\nView results: https://github.test/orchard/api/actions/runs/144327\n\nJobs:\n  * test (linux) succeeded\n  * test (macos) failed (2 annotations)\n\n-- \nManage your notifications: https://github.test/settings/notifications",
        ..Fake::DEFAULT
    },
    Fake {
        from: ("Tomas Lind", "notifications@github.test"),
        subject: "[orchard/web] Dark mode flickers on first load (Issue #765)",
        hours_ago: 49,
        flags: "S",
        account: Account::Work,
        body: "The theme is read after the first paint. Moving it to the head fixes it for me.\n\n-- \nReply to this email directly or view it on GitHub:\nhttps://github.test/orchard/web/issues/765\nUnsubscribe: https://github.test/notifications/unsubscribe/765",
        ..Fake::DEFAULT
    },
    Fake {
        from: ("Ratatui Weekly", "news@ratatui.test"),
        subject: "Ratatui Weekly #88: less boxes, more backgrounds",
        hours_ago: 14,
        html: true,
        body: "<h1>Ratatui Weekly #88</h1><p>This week: why <b>background colours</b> beat box-drawing borders for dense UIs.</p><ul><li>Panels by tint, not by lines</li><li>Components that render themselves</li><li>Testing TUIs with betamax</li></ul><p><a href=\"https://ratatui.rs\">Read more on ratatui.rs</a></p>",
        ..Fake::DEFAULT
    },
    Fake {
        from: ("Charles Babbage", "charles@difference.test"),
        subject: "Difference engine no. 2 - drawings",
        hours_ago: 20,
        attachment: Some("engine-notes.pdf"),
        body: "Rae,\n\nAttached are the revised drawings. The carry mechanism changed again.\n\nCB",
        ..Fake::DEFAULT
    },
    Fake {
        from: ("Parcel Post", "receipts@parcel.test"),
        subject: "Your postage receipt",
        hours_ago: 72,
        flags: "S",
        folder: "Trash",
        body: "One parcel, second class. Thank you for posting with us.",
        ..Fake::DEFAULT
    },
];

/// Senders of the older mail that makes the inbox span several pages, and their subjects; `{n}`
/// is the message's number.
pub const FILLER_SENDERS: [(&str, &str, &str); 6] = [
    ("Rust Blog", "blog@rust.test", "Announcing Rust 1.{n}"),
    (
        "crates.io",
        "noreply@crates.test",
        "Crate published: tui-widget-{n}",
    ),
    ("Hacker Letter", "digest@hn.test", "Top stories, issue {n}"),
    (
        "Calendar",
        "calendar@nitidus.test",
        "Reminder: standup #{n}",
    ),
    (
        "GitHub",
        "noreply@github.test",
        "[nitidus] Issue #{n} opened",
    ),
    (
        "Bookshop",
        "orders@books.test",
        "Your order #{n} has shipped",
    ),
];

/// How many filler messages there are.
pub const FILLER_COUNT: usize = 140;

/// The body of every filler message.
pub const FILLER_BODY: &str = "An older message, here so the mailbox spans more than one page.";

/// A newsletter as its senders write them: laid out in tables, with preview text that is hidden.
const DIGEST: &str = "<html><head><style>.preview { display: none }</style></head><body>
<div class=\"preview\">Stacked changes, tapes and three more &zwnj;&nbsp;&zwnj;&nbsp;</div>
<table width=\"600\"><tr><td>
<table><tr><td><img src=\"https://images.digest.test/logo.png\" alt=\"Terminal Digest\"></td>
<td><a href=\"https://digest.test/41?from=mail&amp;to=web\">Read online</a></td></tr></table>
</td></tr><tr><td>
<h2>Small tools, big wins</h2>
<p>This week: <b>five tools</b> that replace a <em>browser tab</em>, and one that <s>needs</s> gets a new home.</p>
<p><img src=\"cid:chart@digest.test\" width=\"480\" alt=\"Readers per month, up to 17,600 in December\"></p>
<ul><li><a href=\"https://digest.test/41/jj\">Stacked changes</a> without the ceremony</li>
<li><a href=\"https://digest.test/41/tapes\">Tapes</a> that test what a terminal shows</li></ul>
<h3>Try it</h3><pre>jj new trunk
jj describe -m \"One thing\"</pre>
<blockquote>I stopped being afraid of rebasing. <b>Truly.</b></blockquote>
<table><tr><th>Tool</th><th>Stars</th></tr><tr><td>jj</td><td>31k</td></tr><tr><td>betamax</td><td>2k</td></tr></table>
</td></tr><tr><td><p>You get this because you signed up at digest.test.</p>
<img src=\"https://images.digest.test/seen.gif\" width=\"1\" height=\"1\"></td></tr></table></body></html>";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn subjects_are_unique_within_a_folder_so_tests_can_find_messages_by_them() {
        let mut subjects: Vec<(Account, &str, &str)> = MESSAGES
            .iter()
            .map(|fake| (fake.account, fake.folder, fake.subject))
            .collect();
        subjects.sort_unstable_by_key(|&(account, folder, subject)| {
            (account == Account::Work, folder, subject)
        });
        let total = subjects.len();

        subjects.dedup();

        assert_eq!(subjects.len(), total);
    }

    #[test]
    fn flags_are_sorted_maildir_letters() {
        let unsorted: Vec<&str> = MESSAGES
            .iter()
            .map(|fake| fake.flags)
            .filter(|flags| !flags.chars().is_sorted())
            .collect();

        assert_eq!(unsorted, Vec::<&str>::new());
    }

    #[test]
    fn every_reply_points_at_a_message_that_exists() {
        let ids: Vec<&str> = MESSAGES.iter().filter_map(|fake| fake.id).collect();

        let dangling: Vec<&str> = MESSAGES
            .iter()
            .filter_map(|fake| fake.reply_to)
            .filter(|parent| !ids.contains(parent))
            .collect();

        assert_eq!(dangling, Vec::<&str>::new());
    }
}
