Output target/screens/todo.mp4
Source "shared/letter.tape"
Show
Sleep 1s
Type@400ms "gc"
Wait+Screen /Water the plants/
Sleep 2s
Type "x"
Wait+Screen /Done: Renew passport/
Sleep 1.2s
Type "x"
Wait+Screen /Done: Water the plants/
Sleep 1.5s
Type "t"
Wait+Screen /New task/
Sleep 500ms
Type@90ms "Book the canteen"
Tab
Type@90ms "tomorrow 17:00"
Sleep 1s
Enter
Wait+Screen /Added Book the canteen/
Sleep 1s
Screenshot target/screens/todo.png
Sleep 2s
