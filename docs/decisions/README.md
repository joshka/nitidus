# Decisions

Design choices and their reasons. Read the one that applies before changing how nitidus reaches
mail, how it is checked, or how it builds. Add one when a choice would surprise a newcomer.

1. [Himalaya in process](0001-himalaya-in-process.md): mail goes through Himalaya's own commands and
   their JSON, not its Rust types or the io-* crates.
1. [pimdir through Himalaya](0002-pimdir-through-himalaya.md): the local-first store is one more
   backend, synced by Neverest, not a separate design.
1. [Demo and recordings](0003-demo-and-recordings.md): fake accounts and a local SMTP sink; tapes in
   Git and published media in Git LFS.
1. [New crates despite the age rule](0004-crate-age-override.md): builds allow the Pimalaya 1.0
   crates while they are younger than seven days.
1. [A local copy of the mail](0005-local-copy.md): SQLite holds listings, messages and a journal of
   writes, so the screen never waits and a crash loses nothing.
1. [A settings file of its own](0006-settings-file.md): accounts and settings together, not a table
   in Himalaya's config, which refuses keys it doesn't know.
1. [Images in mail](0007-images-in-mail.md): those sent along are drawn, those on the web only on a
   key, as fetching them tells the sender.
1. [Calendars](0008-calendars.md): spoken to over CalDAV in-process, apart from mail, and never
   written to from an old version or offline.
