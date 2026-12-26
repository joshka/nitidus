# Copying part of a message, by a second key.
Output target/screens/copy.gif
Set Shell "bash"
Set Columns 150
Set Rows 26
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
Caption "Y: copy part of this message"
Type@350ms "Y"
Wait+Screen /message id/
Sleep 700ms
Screenshot target/screens/copy-1-parts.png
Sleep 1s
Caption "l: several links, so it asks which"
Type@350ms "l"
Wait+Screen /Copy which link/
Sleep 700ms
Screenshot target/screens/copy-2-links.png
Sleep 1s
Enter
Wait+Screen /Copied the link/
Sleep 700ms
Screenshot target/screens/copy-3-copied.png
Sleep 1.5s
