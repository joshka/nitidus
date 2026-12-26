# The reader below a full-width list, rows in columns.
Output target/screens/wide.gif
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
Caption "The reader beside the list"
Caption "W: the reader below, one row per message in columns"
Type@350ms "W"
Sleep 700ms
Screenshot target/screens/wide-1-below.png
Sleep 1.5s
Type@350ms "jjj"
Sleep 700ms
Screenshot target/screens/wide-2-pr.png
Sleep 1.5s
Type@350ms "T"
Sleep 700ms
Screenshot target/screens/wide-3-threads.png
Sleep 1.5s
