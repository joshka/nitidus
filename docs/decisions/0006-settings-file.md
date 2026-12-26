# 6. A settings file of its own

nitidus reads `~/.config/nitidus/config.toml`. It holds the accounts too, as `[accounts.<name>]`
tables with Himalaya's own keys. Himalaya's file is read only when there are none here.

The first plan was a `[tui]` table in Himalaya's config. That table belongs to himalaya-tui, and
Himalaya refuses keys it doesn't know, so nitidus's settings there would break the `himalaya`
command for the same user.

## Accounts

One file is all a user has to write. Sharing Himalaya's gained little: its config changes between
major versions, and `himalaya` 1.2 opens no account written for the version 3 nitidus is built on.

- The two files are never combined, so an account comes from one place that can be named.
- Himalaya reads every config it finds in its usual places as one. nitidus reads only one, so that a
  file left by an older Himalaya, which version 3 can't read, doesn't spoil the current one. It
  takes the first there is: `$XDG_CONFIG_HOME/himalaya/config.toml`, the same under `~/.config`, the
  platform's own place (`~/Library/Application Support` on macOS), then `~/.himalayarc`. Someone who
  splits a config over several names each with `--config`.
- Files named with `--config` replace both, which is also how the demo keeps the user's accounts
  out.
- Himalaya's commands only read files. Writing one for them would put a second copy of a password on
  disk, so nitidus builds the client from the settings and puts it in the session before a command.
  This uses more of Himalaya's Rust types than [decision 1](0001-himalaya-in-process.md) otherwise
  allows; it stays in `src/mail/accounts.rs`.
- A mistake in the file is given by its line, without quoting it, as the line may hold a password.
- Saving a change to the open account connects again. What was already on its way goes out as the
  account was.

## Settings

- Every setting has a default; the file need not exist.
- A key or a search nitidus doesn't understand is an error at startup, naming the file, because a
  misspelled setting that is ignored looks like a bug in nitidus.
- `nitidus demo` ignores the user's file unless `--settings` names one, so demos and recordings look
  the same everywhere.
