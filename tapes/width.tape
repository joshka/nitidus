# Wrapping a message to the reading width, or to the whole pane.
Output target/screens/width.gif
Set Shell "bash"
Set Columns 150
Set Rows 30
Set FontSize 15
Set Padding 0
Set Theme "TokyoNight"
Set KeyboardOverlay Keys
Set KeyboardOverlayLocation CaptionRow

Hide
Type "clear && ./target/debug/nitidus demo"
Enter
Wait+Screen /Hi Rae/
Sleep 600ms
Show
Sleep 1s
Screenshot target/screens/width-1-reading.png
Caption "=: as wide as the pane"
Type@350ms "="
Wait+Screen /as wide as the pane/
Sleep 700ms
Screenshot target/screens/width-2-pane.png
Sleep 1.5s
Caption "=: back to the reading width"
Type@350ms "="
Wait+Screen /at reading width/
Sleep 1.5s
