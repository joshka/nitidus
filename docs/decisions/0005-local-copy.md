# 5. A local copy of the mail

nitidus keeps what it has listed and read in a SQLite file, `~/.local/share/nitidus/mail.db`, and
draws the screen from that. A mailbox opens at once, and offline; the backend is then asked what
changed. Everything the user does shows immediately and goes out behind the scenes.

## Why not let Himalaya's own stores do it

pimdir is a local-first store, but only for accounts synced by Neverest
([decision 2](0002-pimdir-through-himalaya.md)). Most accounts are plain IMAP, where every listing
is a round trip. The copy holds what Himalaya's `--json` printed, so it works the same over any
backend and nitidus still never talks to a server itself.

## The copy

- The backend is right and the copy is disposable. Deleting the file loses only snoozes and writes
  that had not gone out.
- Listings are kept in the backend's order and compared by position. IMAP sorts by its own idea of
  the date, so comparing dates would find changes where there are none.
- A check lists the first page. When that page shares no message with the copy, or the mailbox's
  total disagrees with it, the whole mailbox is listed in the background (up to `sync.limit`).
- A change the backend has not confirmed is laid over the copy when it is shown, never written into
  it. A refused change then disappears by itself, and a listing asked for before the change cannot
  bring an archived message back.
- Messages are kept by `Message-ID`, because ids change when a message moves.
- The newest of each mailbox (`sync.keep`) are read ahead, one at a time and only while nothing else
  is on its way. Junk, trash, and messages over 5 MB are left out.
- What kept messages say is indexed by SQLite (FTS5), so a search finds words in them at once and
  offline. The backend still answers for the messages that aren't kept.
- A search of every mailbox (`in:all`) is the same search over every copy. Himalaya searches one
  mailbox per command, so the backend is asked about each in turn. A message in several mailboxes is
  listed once, under the first.

## The journal

Moves, deletes, flags, copies, sends and saved drafts are written down before the screen changes.
Moves, deletes and sends then wait a few seconds so undo costs nothing. A run that ends early leaves
its entries, and the next one finishes them:

- Moves, deletes and flags find their messages again by `Message-ID`. An old id must never pick out
  another message. JMAP servers may refuse that search, but a JMAP id stays with its message, so
  there the old ids are looked up and count only with the right `Message-ID` and mailbox.
- A copy that may have been made is looked for where it was going before it is made again.
- A draft that never went out is queued again, with the usual time to take it back.
- A draft that was handed over but not confirmed may have been sent, so it is saved to Drafts and
  never sent again. A duplicate is worse than a question. One being saved may be saved twice: a
  duplicate draft is a nuisance, a lost one is lost.

Each run holds a lock on a file of its own, so two running at once never finish each other's
entries. Entries no run holds are also finished for the accounts that aren't open, and by
`nitidus send`, which has no screen: a scheduler runs it to send mail while nitidus is closed.
nitidus installs no background service of its own; the user's scheduler already is one.

A draft for later is offered to the server once its time to be undone is over. JMAP servers can hold
mail (`HOLDFOR`), which then goes out with nitidus closed. The entry is crossed out only when the
server says it holds the message:

- A server that can't, or refuses, changes nothing: the entry waits and nitidus sends it.
- When the answer is lost, the server is asked what it holds. If that fails too, the draft opens
  again rather than be sent from both.
- The server is the only record of what it holds. `O` asks it, so mail scheduled in another client
  is listed too, and taking a message back needs a connection.
- A held message is in Sent from the start, as nothing moves it there later. In Drafts another
  client could send it again.

## Without a connection

Nothing is handed over until the backend has answered something in this run, and nothing after it
stops answering, until the check for new mail gets through. What failed on the way is told apart by
how far it got:

- The server was never reached: nothing was done, so it goes again as it was, even mail.
- The connection was lost before the answer: it may have been done. Moves, deletes and flags are
  finished as after a run that ended early; mail is not sent again, and its draft opens instead.
- The backend answered and refused: the change is put back, and says why.

Himalaya has no code for the first two, so `worker/outage.rs` reads them from the error's causes.

Himalaya connects before it makes even an empty template, so a draft begun offline starts from the
local copy instead, by the same rules. A test holds the two to the same result.

## Threads

A draft keeps the `Message-ID`s of its conversation. `message reply` reads the message it answers
when it sends, by an id that is wrong once that message is archived, and a reply saved to Drafts
loses the link. So Himalaya builds a reply as a new message, nitidus puts `In-Reply-To` and
`References` before it, and `message send` sends that.

## Consequences

- `rusqlite` with SQLite compiled in, rather than a system library that varies.
- Mail is on disk unencrypted, readable by its owner alone (mode 0600), as with any mail client that
  works offline. An encrypted file would need its key at every start, from a prompt or a keychain,
  and any program running as the same user could ask for it too. Disk encryption covers a lost
  machine without either.
- Snoozes are nitidus's alone. No mail protocol has them, and Himalaya has no command for them, so
  another client goes on showing the message in the inbox. The other way, moving it to a mailbox and
  back, would show everywhere, but the way back needs nitidus running at the right moment. A snoozed
  message that stays visible elsewhere is a nuisance; one that never returns is lost.
