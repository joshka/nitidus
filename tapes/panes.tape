# Scrolling the message from the list, and one pane filling the screen.
Output target/screens/panes.gif
Set Shell "bash"
Set Columns 150
Set Rows 26
Set FontSize 15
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
Caption "The list has the keys"
Sleep 1s
Screenshot target/screens/panes-1-start.png
Caption "J and K scroll the message; the list keeps the keys"
Type@600ms "JJ"
AssertAbsent "Hi Rae"
Sleep 700ms
Screenshot target/screens/panes-2-scrolled.png
Sleep 1.5s
Caption "Z: this pane alone"
Type@350ms "Z"
Wait+Screen /This pane alone/
Sleep 700ms
Screenshot target/screens/panes-3-list-alone.png
Sleep 1s
Caption "Enter follows into the message"
Enter
Sleep 700ms
Screenshot target/screens/panes-4-message-alone.png
Sleep 1.5s
Caption "Esc brings every pane back"
Escape
Wait+Screen /MAILBOXES/
Sleep 1.5s
