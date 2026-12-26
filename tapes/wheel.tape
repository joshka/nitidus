# The wheel slides the list and leaves the selection on its message.
Output target/screens/wheel.gif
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
MouseMove 60 6
Show
Sleep 1s
Caption "The wheel slides the list; the message stays open"
MouseScroll Down 3
Sleep 400ms
MouseScroll Down 3
Sleep 400ms
MouseScroll Down 6
Sleep 700ms
Wait+Screen /Hi Rae/
Screenshot target/screens/wheel-1-scrolled.png
Sleep 1s
Caption "Any key brings the selection back"
Type "k"
Sleep 700ms
Screenshot target/screens/wheel-2-back.png
Sleep 1.5s
