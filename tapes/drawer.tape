# The conversation over the list, while the message it belongs to stays open.
Output target/screens/drawer.gif
Set Shell "bash"
Set Columns 140
Set Rows 36
Set FontSize 15
Set Padding 0
Set Theme "TokyoNight"
Set KeyboardOverlay Keys
Set KeyboardOverlayLocation CaptionRow

Hide
Type "clear && ./target/debug/nitidus --account work demo"
Enter
Wait+Screen /Parcel Post/
Sleep 1500ms
Type "/subject:launch"
Enter
Wait+Screen /Then let's ship/
Sleep 600ms
Show
Caption "The last message of four"
Sleep 1.2s
Screenshot target/screens/drawer-1-message.png
Caption "ctrl-e: the conversation over the list, at what it answers"
Ctrl+E
Wait+Screen /Conversation   3 of 4/
Sleep 1.2s
Screenshot target/screens/drawer-2-open.png
Caption "k: an earlier message, here your own from Sent"
Type "k"
Wait+Screen /2 of 4/
Sleep 1.2s
Screenshot target/screens/drawer-3-earlier.png
Type "k"
Wait+Screen /1 of 4/
Sleep 1s
Caption "enter: open it"
Enter
Wait+Screen /Three things are left/
Sleep 1.2s
Screenshot target/screens/drawer-4-opened.png
Caption "ctrl-e again: what came after it"
Ctrl+E
Wait+Screen /2 of 4/
Sleep 1.5s
Screenshot target/screens/drawer-5-after.png
Escape
Caption "With the message beside the list, the drawer is at its side"
Type "W"
Sleep 800ms
Ctrl+E
Wait+Screen /2 of 4/
Sleep 1.5s
Screenshot target/screens/drawer-6-beside.png
