# The inbox one message at a time.
Output target/screens/focus.gif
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
Caption "i: one message at a time"
Type@350ms "i"
Sleep 700ms
Screenshot target/screens/focus-1-start.png
Sleep 1.5s
Caption "Archive, delete, flag, skip; the next one opens"
Type@350ms "a"
Sleep 700ms
Type@350ms "d"
Sleep 700ms
Type@350ms "f"
Sleep 700ms
Type@350ms "n"
Sleep 700ms
Type@350ms "a"
Sleep 700ms
Type@350ms "a"
Sleep 700ms
Screenshot target/screens/focus-2-progress.png
Sleep 1.5s
Type@120ms "aaaaaaaaaaaaaaaaaaaaaa"
Sleep 700ms
Screenshot target/screens/focus-3-clear.png
Sleep 1.5s
