# Archive, delete and flag, each taken back with u, and done again with &.
Output target/screens/undo.gif
Set Shell "bash"
Set Columns 150
Set Rows 38
Set FontSize 15
Set Padding 0
Set Theme "TokyoNight"
Set KeyboardOverlay Keys
Set KeyboardOverlayLocation CaptionRow

Hide
Type "clear && ./target/debug/nitidus --account work demo"
Enter
Wait+Screen /Nightly build passed/
Sleep 600ms
Show
Sleep 1s
Caption "a: archive"
Type@350ms "a"
Sleep 700ms
Screenshot target/screens/undo-1-archived.png
Sleep 1.5s
Caption "u: undo, before the backend ever saw it"
Type@350ms "u"
Sleep 700ms
Screenshot target/screens/undo-2-undone.png
Sleep 1.5s
Caption "Mark three, delete them, undo the batch"
Type@350ms "xxx"
Sleep 700ms
Type@350ms "d"
Sleep 700ms
Screenshot target/screens/undo-3-deleted.png
Sleep 1.5s
Type@350ms "u"
Sleep 700ms
Screenshot target/screens/undo-4-back.png
Sleep 1.5s
Caption "&: redo, then u to undo that too"
Type@350ms "&"
Sleep 700ms
Screenshot target/screens/undo-5-redone.png
Sleep 1.5s
Type@350ms "u"
Sleep 1.5s
