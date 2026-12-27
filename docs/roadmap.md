# Roadmap

What comes next, each item sized for one change. Delete an item in the change that lands it; the
history records what was done.

## Next

Roughly in order; each is one change with tests and, when visible, a tape.

1. Instant new mail over IMAP (`IDLE`), as over JMAP. Himalaya keeps its IMAP client to itself, so
   it needs a way to watch a mailbox there first.
1. pimdir: run `neverest sync --queue-only` after writes, and mark queued messages in the list
   ([decision 2](decisions/0002-pimdir-through-himalaya.md)).
1. Mailboxes: show nested folders as a tree; create a mailbox from the move picker.
1. Configuration: detect a light terminal with an OSC 11 query; a sort order.
1. Offline: creating, renaming and deleting mailboxes still need a connection.
1. Larger: a unified inbox across accounts.
1. Calendar: move an event that repeats, one time of it or all; add an accepted invitation when the
   server doesn't; write offline ([decision 8](decisions/0008-calendars.md)).
1. Tasks: make one from a message, with a link back to it; move one that repeats.
1. Images in mail: keep them in the local copy to show offline, and show them in whole conversations
   ([decision 7](decisions/0007-images-in-mail.md)).
