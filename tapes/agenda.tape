Output target/screens/agenda.mp4
Source "shared/letter.tape"
Show
Sleep 1s
Type@400ms "gc"
Wait+Screen /Coming up/
Sleep 2.5s
Type "n"
Wait+Screen /New event/
Sleep 500ms
Type@90ms "Coffee with Grace"
Tab
Ctrl+U
Type@90ms "tomorrow 15:00"
Tab
Type@90ms "Canteen"
Sleep 1s
Enter
Wait+Screen /Coffee with Grace/
Sleep 1s
Screenshot target/screens/agenda.png
Sleep 2s
