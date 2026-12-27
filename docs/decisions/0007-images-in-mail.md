# 7. Images in mail

Images in HTML mail are drawn in the message, where the page has them. Those sent along with the
message are read and drawn unasked. Those on the web are fetched only when the user presses a key,
for that message, that time.

## Why the web waits for a key

Fetching an image tells its server that the mail was read, when, and from which address on the
network. Senders give each recipient an address of their own to learn just that. So:

- There is no setting to always load them, and no list of trusted senders.
- Images the page makes 2 pixels wide or tall, or less, are never fetched, asked for or not. They
  are there to report back or to space the page out.
- A request carries no cookies and no referrer, and names only nitidus.

## When the HTML is read instead of the text

A message with plain text is read as that text, and its HTML left alone. One with images to see is
the exception, as the text alone can't say where they go. It switches when images came with the
message, or once those on the web are loaded.

## Drawing

[ratatui-image](https://crates.io/crates/ratatui-image) asks the terminal at startup how it draws
images: the kitty, iTerm2 or sixel protocol.

- Where there is none of them, images sent along show as their words after a `▣`, and nothing is
  read or offered. Colored blocks work everywhere but can't show a logo or a screenshot, so they are
  a setting (`images = "blocks"`), not the default.
- A terminal draws an image over cells that must then be left alone. So images are drawn last in
  each frame, and one that a panel, a notice or dimming has reached is left out until it is gone.
- `html2text` lays images out as words. Each image to be drawn gets a one-character mark for words,
  which is found again in the lines, so nitidus needs no layout of its own. Images stand above or
  below their line, side by side where they fit.
- A page is white, and most see-through logos are dark words made for it. Images with clear parts
  get a white page behind them, or a dark one when they are bright themselves.

## Consequences

- Images aren't in the local copy, so they are read again each time and missing offline.
- Whole conversations (`E`, `ctrl-e`) show plain text, without images.
- `ureq` is the only part of nitidus that talks to a server mail names; it is used in `src/web.rs`
  alone.
