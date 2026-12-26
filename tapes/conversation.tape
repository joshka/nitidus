# A whole conversation with the answers from Sent, finding text in it, and leaving a mailing list.
Output target/screens/conversation.gif
Set Shell "bash"
Set Columns 130
Set Rows 40
Set FontSize 16
Set Padding 8
Set Theme "TokyoNight"

Hide
Type "clear && ./target/debug/nitidus --account work demo"
Enter
Wait+Screen /Parcel Post/
Sleep 1500ms
Type "/"
Type "subject:launch"
Enter
Wait+Screen /Then let's ship/
Show
Sleep 1s
Screenshot target/screens/conversation-1-message.png
Type "E"
Wait+Screen /one naming nit/
Sleep 1500ms
Screenshot target/screens/conversation-2-whole.png
Sleep 1s
Ctrl+F
Wait+Screen /Find in this message/
Type@80ms "guide"
Enter
Wait+Screen /1 of 4/
Sleep 800ms
Ctrl+F
Sleep 300ms
Enter
Wait+Screen /2 of 4/
Sleep 1s
Screenshot target/screens/conversation-3-find.png
Escape
Sleep 500ms
Type "/"
Ctrl+U
Type@50ms "subject:digest"
Enter
Wait+Screen /five tools/
Sleep 1s
Screenshot target/screens/conversation-4-html.png
Type "U"
Wait+Screen /Write to leave@digest.test/
Sleep 1s
Screenshot target/screens/conversation-5-leave.png
Type "y"
Wait+Screen /u to undo|Sending/
Sleep 1500ms
