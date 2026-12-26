Output target/screens/reply.mp4
Source "shared/letter.tape"
Show
Sleep 1s
Type "r"
Wait+Screen "Subject: Re:"
Sleep 1s
Type@60ms "/^>"
Enter
Type "O"
Type@75ms "Row 4 checks out. Let's use the variable cards."
Enter
Escape
Sleep 1s
Type@120ms ":wq"
Enter
Wait+Screen "Reply"
Sleep 1s
Screenshot target/screens/reply.png
Sleep 2s
Type "s"
Wait+Screen "Message sent"
Sleep 2s
