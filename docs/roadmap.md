# Roadmap

What comes next, each item sized for one change. Delete an item in the change that lands it; the
history records what was done.

## Next

Roughly in order; each is one change with tests and, when visible, a tape.

1. Instant new mail through IMAP IDLE instead of polling.
1. pimdir: run `neverest sync --queue-only` after writes, and mark queued messages in the list
   ([decision 2](decisions/0002-pimdir-through-himalaya.md)).
1. Mailboxes: show nested folders as a tree; create a mailbox from the move picker.
1. Configuration: detect a light terminal with an OSC 11 query; a sort order.
1. Offline: only messages opened before, and those next to them, can be read or answered; keep the
   newest of each mailbox. Copying, mailbox changes and saving to Drafts still need a connection.
1. Larger: a unified inbox across accounts, search across mailboxes, acting on every result of a
   search the backend answered.
