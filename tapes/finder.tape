# One box for commands, mailboxes, people and searches.
Output target/screens/finder.gif
Set Shell "bash"
Set Columns 140
Set Rows 36
Set FontSize 15
Set Padding 0
Set Theme "TokyoNight"
Set KeyboardOverlay Keys
Set KeyboardOverlayLocation CaptionRow

Hide
Type "clear && ./target/debug/nitidus demo"
Enter
Wait+Screen /Ada Lovelace/
Sleep 1500ms
Show
Sleep 600ms
Caption "ctrl-k: one box for everything"
Ctrl+K
Wait+Screen /Find a command/
Sleep 1.2s
Screenshot target/screens/finder-1-open.png
Caption "Commands and mailboxes"
Type@150ms "arch"
Sleep 1.2s
Screenshot target/screens/finder-2-places.png
Ctrl+U
Caption "People, to write to or hear from"
Type@150ms "grace"
Sleep 1.2s
Screenshot target/screens/finder-3-person.png
Down
Sleep 500ms
Enter
Wait+Screen /All mailboxes/
Sleep 1.2s
Screenshot target/screens/finder-4-mail-from.png
Escape
Sleep 500ms
Caption "Or anything else, as a search"
Ctrl+K
Sleep 400ms
Type@100ms "compiler"
Sleep 1.2s
Screenshot target/screens/finder-5-search.png
Enter
Sleep 1.5s
Screenshot target/screens/finder-6-found.png
