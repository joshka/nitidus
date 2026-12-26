# Search every mailbox, then act on all of the results at once.
Output target/screens/everywhere.gif
Set Shell "bash"
Set Columns 120
Set Rows 34
Set FontSize 16
Set Padding 0
Set Theme "TokyoNight"
Set KeyboardOverlay Keys
Set KeyboardOverlayLocation CaptionRow

Hide
Type "clear && ./target/debug/nitidus demo"
Enter
Wait+Screen /Ada Lovelace/
Sleep 600ms
Show
Sleep 1s
Caption "\: search every mailbox"
Type@350ms "\\"
Wait+Screen "All mailboxes"
Sleep 800ms
Type@120ms "from:ada"
Sleep 800ms
Screenshot target/screens/everywhere-1-typing.png
Enter
Sleep 1.5s
Screenshot target/screens/everywhere-2-found.png
Caption "V: mark every result, a: archive them"
Type@350ms "V"
Sleep 1s
Screenshot target/screens/everywhere-3-marked.png
Type@350ms "a"
Sleep 1.2s
Screenshot target/screens/everywhere-4-archived.png
Caption "u: put them all back where they were"
Type@350ms "u"
Wait+Screen "Put back"
Sleep 700ms
Screenshot target/screens/everywhere-5-back.png
Sleep 2s
