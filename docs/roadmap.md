# Roadmap

What is known to be wrong and what comes next, each item sized for one change. Delete an item in the
change that lands it; the history records what was done.

## Known bugs

1. A saved draft of a reply, opened again and sent, no longer threads under the message it answers:
   Himalaya's `message compose` takes no `In-Reply-To`.

## Next

Roughly in order; each is one change with tests and, when visible, a tape.

1. Instant new mail through IMAP IDLE instead of polling.
1. pimdir: run `neverest sync --queue-only` after writes, and mark queued messages in the list
   ([decision 2](decisions/0002-pimdir-through-himalaya.md)).
1. Mailboxes: show nested folders as a tree; create a mailbox from the move picker.
1. Configuration: detect a light terminal with an OSC 11 query; a sort order; take up a changed
   theme while running.
1. Offline writes: a move or flag made without a connection is refused and put back; queue it until
   the connection returns.
1. Larger: a unified inbox across accounts, search across mailboxes, acting on every result of a
   search the backend answered.
