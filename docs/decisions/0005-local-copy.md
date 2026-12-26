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

## The journal

Moves, deletes and sends are written down before the screen changes, then wait a few seconds so undo
costs nothing. A run that ends early leaves its entries, and the next one finishes them:

- Moves and deletes find their messages again by `Message-ID`. An old id must never pick out another
  message.
- A draft that never went out is queued again, with the usual time to take it back.
- A draft that was handed over but not confirmed may have been sent, so it is saved to Drafts and
  never sent again. A duplicate is worse than a question.

Each run holds a lock on a file of its own, so two running at once never finish each other's
entries.

## Consequences

- `rusqlite` with SQLite compiled in, rather than a system library that varies.
- Mail is on disk unencrypted, readable by its owner alone (mode 0600), as with any mail client that
  works offline.
