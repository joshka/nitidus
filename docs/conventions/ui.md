# UI conventions

- Tell panels apart by background tint, not borders. Box-drawing lines cost a row or column each and
  make a dense screen busy; a tint separates without using space.
- Keep the list and the reader at 1.18:1 or more apart: they meet with no line or gap between them.
  Where the reader sits under one-line rows, its subject is a bar in the `chip` tint. The theme test
  checks both.
- Dim the screen behind a floating panel (`Backdrop`), except the status bar, whose hints are for
  the panel. The quick reply and the conversation drawer don't dim, since the message beside them is
  being read, and nor do the theme picker, whose choice is tried on the screen, and the hints for a
  second key, which would make the screen flash on every `gg`.
- Give every panel a background of its own, not the reader's. An image in the reader gives way where
  the background is no longer the reader's, or the terminal would draw it over the panel.
- Show selection, marks, and focus with a filled background and a one-cell accent edge, never by
  reversing colors or adding brackets.
- Name colors by role in `src/ui/theme.rs` (`dim`, `faint`, `accent`, `selected`). Components never
  use a raw color, so a theme is one table.
- Keep text readable: body text and `dim` at 4.5:1 or more against every surface they sit on,
  `faint` at 3:1 and never on a selected row. The theme test checks every palette; a new color or
  surface goes into it.
- Never show state by color alone. Pair it with a glyph or a word (`●` unread, `★` flagged, `✓`
  marked, "queued for sync").
- Keys live in one table, `src/app/keymap.rs`: dispatch, the status bar's hints and the help sheet
  all read it, so a binding changes in one place. Overlays (pickers, prompts, questions) handle
  their own keys and answer with an `Outcome`.
- Each component owns its state and draws itself through `Widget`. `App` routes keys and worker
  answers; it doesn't draw rows or know a component's layout.
- Never block the event loop on the backend. Send the request to the worker, show what is running in
  the top bar, and fold the answer in when it arrives. Update the screen first when the outcome is
  predictable (a flag, a move), and reload when the receipt names a failure.
- Say what happened in the status bar, from the receipt: what was done, how many, and what failed.
- Lay out for 110 columns and up as three panes, and for narrower terminals as one pane at a time.
- Check a visible change by recording it with betamax from `nitidus demo`, never from a real
  account. Keep tapes in `tapes/` and their output in the ignored `target/screens/`.
- Show the keys pressed (`Set KeyboardOverlay Keys`) and caption each step (`Caption "..."`) in a
  tape made for a PR, so a reviewer can follow it without the tape beside it. betamax comes from
  `.config/mise.toml`.
