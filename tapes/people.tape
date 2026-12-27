Output target/screens/people.mp4
Source "shared/letter.tape"
Show
Sleep 1s
Type "c"
Wait+Screen /New message to/
Type@180ms "kath"
Wait+Screen /Katherine Johnson/
Sleep 1.5s
Escape
Sleep 500ms
Ctrl+K
Wait+Screen /Find a command/
Type@150ms "contacts"
Sleep 500ms
Enter
Wait+Screen /Alan Turing/
Sleep 1.5s
Enter
Wait+Screen /Copy \+44/
Sleep 1s
Screenshot target/screens/people.png
Sleep 2s
