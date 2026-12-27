# Mail conventions

- Reach mail only through Himalaya's commands, run in-process with an argv nitidus builds, and
  decode their `--json` output. That output is Himalaya's versioned contract; its Rust types are
  not, so nitidus avoids them. The exceptions are the account's address and signature, which no
  command prints, `src/mail/accounts.rs`, which opens accounts written in nitidus's settings
  ([decision 6](../decisions/0006-settings-file.md)), and `src/mail/client/push.rs`, which listens
  for changes, as no command goes on answering. What no command does but the server can goes through
  `jmap request`, as holding mail, masked addresses and contacts do (`src/mail/client/jmap.rs`).
- Don't take a server's word that it can hold mail. Read back when it will send each message, since
  one that ignores the delay sends it at once.
- Build an argv one value per element and put `--` before ids and paths, so no value is read as a
  flag or split like a shell line. Pass message bodies through a temporary file, never inline.
- Let Himalaya build and send messages. Compose, reply, and forward start from its JSON template and
  go back through its flags, with `--posting-style none` and an empty `--signature`, as the body the
  user edited already holds the quote and signature. nitidus writes no MIME of its own, only the two
  threading headers it puts before a built reply ([decision 5](../decisions/0005-local-copy.md)) and
  the `method=REPLY` label on the calendar part of an answer to an invitation, which `--attach`
  can't give and calendars need.
- Never send mail twice. A send whose answer was lost opens the draft again; other writes may be
  repeated, finding their messages by `Message-ID` (`MailClient::find_messages`).
- Treat a partial outcome as a result: act on what succeeded and report each item that failed.
- A backend may queue writes for a sync engine (pimdir). Show the change at once and say it is
  queued; never claim a queued send was sent.
- Treat message content as untrusted. Render it as text, never interpret terminal escapes from it,
  and open links or attachments only on an explicit key. The same goes for anything that asks a
  server the message names, such as its images on the web
  ([decision 7](../decisions/0007-images-in-mail.md)).
- Name the version (`ETag`) an event was listed with in every change to it, and give up when the
  server holds another. Ask before a write that guests may be told about
  ([decision 8](../decisions/0008-calendars.md)).
- Keep the demo honest: `nitidus demo` uses the same code paths as a real account, with fake Maildir
  (or pimdir) data and a local SMTP sink, so recordings and tests show real behavior.
