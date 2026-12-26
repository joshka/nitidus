# 6. A settings file of its own

nitidus reads `~/.config/nitidus/config.toml`. Accounts stay in Himalaya's file.

The first plan was a `[tui]` table in Himalaya's config. That table belongs to himalaya-tui, and
Himalaya refuses keys it doesn't know, so nitidus's settings there would break the `himalaya`
command for the same user.

- Every setting has a default; the file need not exist.
- A key or a search nitidus doesn't understand is an error at startup, naming the file, because a
  misspelled setting that is ignored looks like a bug in nitidus.
- `nitidus demo` ignores the user's file unless `--settings` names one, so demos and recordings look
  the same everywhere.
