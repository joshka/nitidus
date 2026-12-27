# nitidus

A terminal mail client written in Rust, on [Himalaya] and [Ratatui].

> [!NOTE]
> nitidus is an experiment built quickly with AI coding agents, shared for the ideas rather than as
> a client to rely on. Contributions aren't being sought; see [CONTRIBUTING.md](CONTRIBUTING.md).

![nitidus showing the demo inbox: mailboxes on the left, messages grouped by date, and the open message on the right](https://github.com/joshka/nitidus/releases/download/readme-assets/nitidus.png)

[The nitidus site](https://www.joshka.net/nitidus/) shows reading, finding, searching, replying,
undo, themes, the calendar, tasks, contacts and images in ten short Betamax recordings.

A captioned tour of each feature on the demo account (95 seconds):

<!-- GitHub plays an attached video inline only from a bare URL on its own line. -->
<!-- rumdl-disable-next-line MD034 -->
https://github.com/user-attachments/assets/26e6ffcb-067c-4885-be8f-81f25b8a5bfe

## Why the name?

This app is a front end to the CLI mail client [Himalaya], and is based on a Rust TUI crate named
[Ratatui]. *Rattus Nitidus* is the scientific name for the [Himalayan field rat].

[Himalaya]: https://pimalaya.org/himalaya/
[Ratatui]: https://crates.io/crates/ratatui
[Himalayan field rat]: https://en.wikipedia.org/wiki/Himalayan_field_rat

## Running

nitidus uses [Himalaya] 3 as a library, so it supports every backend Himalaya does (IMAP, JMAP,
Gmail, Microsoft Graph, Maildir, mbox, pimdir). Add an [account](#accounts) first, unless Himalaya 3
already has one.

```shell
nitidus                  # default account
nitidus -a work -m Archive
nitidus demo             # a fake Maildir account, no login needed
```

## What it does

- Every backend Himalaya supports, configured beside the other settings; switch accounts with `A`.
- Mailboxes: browse, create, rename, delete. The envelope list pages through the whole mailbox,
  groups by date or by thread (`T`), shows one line per message when compact (`C`), and picks up new
  mail as it arrives over JMAP, or every 30 seconds.
- Instant and offline: mail that was listed or read is kept in a local database, so mailboxes open
  at once and stay readable without a connection. Moves, flags and mail written offline wait, and go
  out when the connection returns.
- Notifications folded: conversations and runs of automated mail share a row (`b`), and subjects
  from GitHub and CI are tidied into a repository, a result and a number (`t`).
- Reading: plain text and HTML with its headings, lists, bold and links, quoted text set off, the
  whole conversation with your replies from Sent (`E`) or beside the message (`ctrl-e`), find in a
  message (`ctrl-f`), attachments to open or save, a link picker, and the code or page a message is
  about on one key (`.`).
- Images: those sent along with HTML mail are drawn in place in terminals that can (kitty, Ghostty,
  iTerm2, WezTerm and others with sixel), and named elsewhere. Those on the web stay unloaded until
  `,`, since loading them tells the sender you read the mail.
- Invitations: when, where and who is hosting, in your own time zone; `.` then `y`, `m` or `n` tells
  the host whether you are coming.
- Triage: read, flag, archive, delete (to the trash; asks first inside it), report spam or take the
  report back (`!`), move or copy through a mailbox picker, all on one message, on marked ones, or
  on every message like this one (`*`).
- Undo: a move, delete or send waits five seconds before it goes out, and `u` brings messages back
  even after that. What had not gone out when nitidus stopped is finished by the next run.
- Later: hide a message until this evening, Monday or any time you type (`w`). Only nitidus knows
  about it; other mail clients still show the message.
- Search: narrows as you type, by sender, subject, date or what messages say. `\` searches every
  mailbox, and `V` marks every result to act on, loading those still to come.
- Views and rules: keep a search in the sidebar (`v`), and have new mail filed by rules made from a
  message (`M`).
- Writing: a quick reply typed under the message (`Q`), or compose, reply, reply all, forward and
  reopen drafts in `$EDITOR`, with recipients completed from the people you write to. Then review,
  attach files, and send, send later or save. Sending goes through Himalaya (SMTP, JMAP, Gmail,
  Graph). A reply goes out from whichever of your addresses it was written to, and `f` on the review
  screen picks another. A draft being written survives a crash.
- Contacts, where the account has them over JMAP (Fastmail): recipients are completed from the
  address book too, by name, nickname or organization. `ctrl-k` looks someone up, to write to them,
  find their mail or copy their number. The address book is kept for reading offline, and nitidus
  never changes it.
- Calendar, over CalDAV (tried with Fastmail and Radicale): `g c` shows what is coming up across all
  your calendars, and makes, changes and deletes events. An invitation shows what it clashes with
  and what else is on that day. An event someone changed meanwhile is never overwritten.
- Tasks, from the same server: the calendar lists what is overdue, due and for whenever, and `x`
  ticks one off or takes that back. `t` adds one; they are changed and deleted as events are.
  Ticking off a task that repeats leaves the next time to do.
- Masked addresses, where the account has them (Fastmail): make one for a site, see what each gets,
  and stop the mail of one that gets junk. They are in the `ctrl-k` box.
- One box (`ctrl-k` or `:`) for any command, mailbox, view, person to write to or hear from, or
  search, and the mouse for clicking and scrolling.
- Themes: dark, light and four after well-known palettes, tried on as you pick (`P`), all with text
  contrast checked by a test.

## Keys

| Keys                              | Action                                                                  |
| --------------------------------- | ----------------------------------------------------------------------- |
| `j` `k` `home` `G`, `tab` `h` `l` | move, switch pane                                                       |
| `g` then a key                    | go to a mailbox or view; `gg` is the top                                |
| `g` `c`                           | the calendar: `n` event, `t` task, `enter` change, `d` delete, `x` done |
| `ctrl-k` or `:`                   | find any command, mailbox, person or message by typing                  |
| `enter`, `esc`                    | open, back / clear marks / clear search                                 |
| `s` `f`, `I` `N`                  | toggle read / flag, mark read / unread                                  |
| `a` `d` `m` `y`                   | archive, delete, move to…, copy to…                                     |
| `+`                               | add or take off a label (JMAP accounts, where labels are mailboxes)     |
| `!`                               | report spam; in the spam mailbox, not spam                              |
| `u` `&`                           | undo, redo                                                              |
| `w`                               | hide until later                                                        |
| `~`                               | mute the conversation: archive it and what is added later (JMAP, IMAP)  |
| `M` `X`                           | make a rule from this message, run the rules here                       |
| `x` (or `space`), `V`, `*`        | mark, mark all, mark messages like this                                 |
| `c`, `r` `R`, `F`, `e`            | compose, reply / reply all, forward, edit a draft                       |
| `Q`                               | quick reply: `ctrl-s` sends, `ctrl-o` opens the editor, `esc` reviews   |
| `O`                               | messages waiting to be sent later                                       |
| `E`, `ctrl-e`, `ctrl-f`           | the whole conversation, the same at the side, find in the message       |
| `J` `K`, `ctrl-d` `ctrl-u`        | scroll the message from the list, by lines or pages                     |
| `.`, `U`                          | answer an invitation, copy a code or open a page; unsubscribe           |
| `Y`, then `t` `s` `f` `l` `i`     | copy the text, subject, sender, a link or the message id                |
| `o` `S`                           | open / save attachments                                                 |
| `L` `1`–`9` `B` `H`               | links, open one by number, open HTML in a browser, message source       |
| `,`                               | load this message's images from the web                                 |
| `/`, `v`                          | search (`from:ada is:unread has:attachment date:2d`), keep it as a view |
| `\`, or `in:all` in a search      | search every mailbox but spam and trash                                 |
| `ctrl-r`, `T`, `C`, `b` `z`, `t`  | refresh, threads, compact, bundles, unfold one, tidy subjects           |
| `W`, `Z`, `i`                     | reader below or beside, one pane alone, one message at a time           |
| `\|`                              | hide the sidebar except while it is in use                              |
| `=`                               | wrap messages to the reading width, or to the whole pane                |
| `n` `R` `D` (mailbox pane)        | new, rename, delete mailbox                                             |
| `A`, `P`, `?`, `q`                | switch account, pick a theme, help, quit                                |

With `key-style = "fastmail"` in the settings, keys that mean something in Fastmail's web app do the
same here: `y` archives, `d` or `#` deletes, `m` or `v` moves, `l` labels, `s` flags, `b` hides
until later, `M` mutes, `I` and `U` mark read and unread, `a` replies to all, `f` forwards, `z`
undoes, `u` refreshes or leaves the message, `o` opens, and `j` and `k` in a message go to the next
and previous one. The rest stay as above, and a command whose key was taken has another; `?` shows
them all.

The composer opens your `$VISUAL` / `$EDITOR` on a plain file: headers (`To:`, `Cc:`, `Bcc:`,
`Subject:`, and `Attach:` lines naming files), a blank line, then the body. Back in nitidus you
review it: `s` sends, `w` sends later, `d` saves a draft, `t` `c` `b` change To, Cc and Bcc, `a`
attaches and `A` detaches a file, `e` edits again, `x` discards. A message set to go out later is
handed to the server where that can hold it (JMAP, up to the server's limit) and goes out with
nitidus closed; until then it is in Sent. Elsewhere it goes out while nitidus is running, whichever
account is open, or when it next starts. To send it with nitidus closed there too, have cron or
launchd run `nitidus send` every few minutes; it needs passwords it can read without asking. `O`
lists what waits, and opens a message again instead of sending it.

## Accounts

Accounts go in `~/.config/nitidus/config.toml`, below any [settings](#settings) that aren't in a
table of their own:

```toml
[accounts.fastmail]
default = true
email = "you@example.com"
display-name = "Your Name"

imap.server = "imaps://imap.fastmail.com"
imap.sasl.plain.username = "you@example.com"
imap.sasl.plain.password.command = "pass show fastmail"

smtp.server = "smtps://smtp.fastmail.com"
smtp.sasl.plain.username = "you@example.com"
smtp.sasl.plain.password.command = "pass show fastmail"
```

The keys are Himalaya's, so an `[accounts.…]` table from its config works unchanged; its
[sample config](https://github.com/pimalaya/himalaya/blob/master/config.sample.toml) lists them all.
Only the tables move: a `signature` or `display-name` above them goes into each account.

Without accounts there, nitidus reads Himalaya's own config, `~/.config/himalaya/config.toml`, or
the first other place Himalaya looks that has one. No two of these files are ever combined.
`--config` names a Himalaya config to use instead of either.

## Settings

How nitidus shows and handles mail is in `~/.config/nitidus/config.toml` too. Every setting may be
left out. Changes, also to accounts, apply as soon as the file is saved. These are the defaults,
with examples for the parts that start empty:

```toml
theme = "auto"            # or dark, light, catppuccin, catppuccin-latte, gruvbox, nord; `P` sets it
key-style = "nitidus"     # or fastmail
mouse = "on"              # off leaves clicks and text selection to the terminal

[list]
reader = "below"          # or beside
sidebar = "shown"         # or when-used, to hide it until you go to it
bundles = true
tidy-subjects = true

[read]
seen-after = 1.0          # seconds shown before a message counts as read
fetch-ahead = 2
width = 84                # the most columns a message is wrapped to
images = "auto"           # or blocks, for colored blocks where the terminal can't draw; or off

[undo]
seconds = 5

[sync]
check-every = 30          # seconds; JMAP servers also say at once when mail arrives
limit = 10000             # newest messages kept per mailbox; searches reach the rest
keep = 100                # newest messages of each mailbox fetched to read offline

[notify]
new-mail = true           # only while another window is in front
# command = "terminal-notifier"   # run with a title and a text, instead of asking the terminal

[senders]                 # more addresses to send from, by account
fastmail = ["you@example.org", "The Shop <shop@example.org>"]

[calendar]                # shown whichever account is open
server = "https://caldav.fastmail.com/dav/"
username = "you@example.com"
password.command = "pass show fastmail-calendar"  # an app password that may read calendars

[keys]                    # any command, by its name in the `:` list with dashes for spaces
archive = "e"
quit = ["ctrl-q", "q"]

[[views]]                 # these replace the built-in views
name = "Priya"
query = "from:priya is:unread"

[[rules]]                 # for new mail in the inbox; `M` writes these for you
match = "from:dependabot"
do = ["read", "archive"]
```

The local copy of the mail is `~/.local/share/nitidus/mail.db`, readable only by you and not
encrypted. Deleting it loses only what is hidden until later, a draft being written, and anything
not sent yet.

## The demo

`nitidus demo` writes two fake Maildir accounts to a temporary directory and starts an SMTP server
on localhost that accepts everything. Mail sent to the demo address (`rae@nitidus.test`) comes back
to its inbox, so the whole send path runs with no real server. Its calendars are on a CalDAV server
of its own.

## Screenshots

Recorded with [betamax](https://github.com/joshka/betamax) from `tapes/*.tape` against
`nitidus demo`. Output goes to `target/screens/` (not committed):

```shell
cargo build && for t in tapes/*.tape; do betamax run "$t"; done
```
