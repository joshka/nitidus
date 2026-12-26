# Hiding the sidebar, which comes back while it has the keys.
Output target/screens/sidebar.gif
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
Wait+Screen /Ada Lovelace/
Sleep 600ms
Show
Sleep 1s
Caption "|: hide the sidebar"
Type@350ms "|"
Wait+Screen /Sidebar hidden/
Sleep 700ms
Screenshot target/screens/sidebar-1-hidden.png
Sleep 1s
Caption "h: go to it, and it is there"
Type@350ms "h"
Wait+Screen /MAILBOXES/
Type@350ms "jj"
Sleep 700ms
Screenshot target/screens/sidebar-2-used.png
Sleep 1s
Caption "enter: open the mailbox, and it is gone again"
Enter
Sleep 700ms
AssertAbsent "MAILBOXES"
Screenshot target/screens/sidebar-3-gone.png
Sleep 1.5s
