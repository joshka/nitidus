# Two-step keys with a hint panel, and a command palette.
Output target/screens/palette.gif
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
Caption "g waits for a second key and shows them all"
Type@350ms "g"
Sleep 700ms
Screenshot target/screens/palette-1-go.png
Sleep 1.5s
Caption "g a: the archive"
Type@350ms "a"
Sleep 700ms
Screenshot target/screens/palette-2-archive.png
Sleep 1.5s
Type@350ms "g"
Sleep 700ms
Type@350ms "i"
Sleep 700ms
Caption "Any command by name: :"
Type ":"
Sleep 700ms
Type@120ms "mes sou"
Sleep 700ms
Screenshot target/screens/palette-3-find.png
Sleep 1.5s
Enter
Sleep 700ms
Screenshot target/screens/palette-4-ran.png
Sleep 1.5s
