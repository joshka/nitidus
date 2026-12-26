# 3. Demo and recordings

## The demo

`nitidus demo` writes two Maildir accounts (`demo` and `work`) to a temporary directory and starts
an SMTP server on localhost that accepts everything; mail to `rae@nitidus.test` comes back to the
demo inbox. `--pimdir` seeds a pimdir store instead. `--dir <path> --setup-only` writes the accounts
and prints the config path, to point another client (himalaya, himalaya-tui) at the same mail.

The demo uses the same code paths as a real account, so tests (`demo::create`, `demo::create_at`
with a fixed time) and recordings show real behavior. Never test or record against a real account.

## Recordings

Tapes live in `tapes/` and run with betamax (`just tape <name>`, `just tapes`); they write to the
ignored `target/screens/`. Keep the binaries out of Git history. Only the three videos and their
posters for [the site](../../site/index.html) have Git LFS pointers in the repository.

Run `just record-site` with Betamax, Vim, ffmpeg and Git LFS installed to refresh those pointers.
Run `just site` and open `target/site/index.html` to check playback. In a fresh jj workspace, fetch
the LFS objects first if they aren't local. Before pushing with jj, upload the objects with
`git lfs push origin "$(jj log --no-graph -r @ -T commit_id)"` from the change with the pointers.

Pages uses GitHub Actions as its source. The workflow checks out LFS content, checks each file's
media type, and publishes only `site/` from `main`.

- Share progress as moving pictures while working, linked in the conversation as they are made: MP4
  or WebM for long or captioned runs, GIF for short ones.
- `tapes/tour.tape` uses `Caption` to explain each step; keep it covering every feature.
- Tapes set `EDITOR="vim -Nu NONE"` so composing can be scripted, and `NITIDUS_DOWNLOADS` so saved
  attachments stay in `target/`.
- `tapes/himalaya-tui.tape` records himalaya-tui on the same demo mail; it needs `HIMALAYA_TUI` set
  to a built binary.
