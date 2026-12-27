# Tasks with the calendar: what is overdue, due and for whenever, ticking it off, and adding one.
Output target/screens/tasks.gif
Output target/screens/tasks.mp4
Set Shell "bash"
Set Columns 150
Set Rows 36
Set FontSize 15
Set Padding 0
Set Theme "TokyoNight"
Set KeyboardOverlay Keys
Set KeyboardOverlayLocation CaptionRow

Hide
Type "clear && ./target/debug/nitidus demo"
Enter
Wait+Screen /Ada Lovelace/
Sleep 1s
Show
Caption "g c: what is coming up, with what is to be done"
Type@350ms "gc"
Wait+Screen /Water the plants/
Sleep 2s
Screenshot target/screens/tasks-1-agenda.png
Caption "x: done"
Type "x"
Wait+Screen /Done: Renew passport/
Sleep 1.5s
Screenshot target/screens/tasks-2-done.png
Caption "x: a task that repeats comes back when it is next due"
Type "x"
Wait+Screen /Done: Water the plants/
Sleep 2s
Screenshot target/screens/tasks-3-repeats.png
Caption "x again: not done after all"
Type@250ms "jj"
Sleep 500ms
Type "x"
Wait+Screen /to be done again/
Sleep 2s
Screenshot target/screens/tasks-4-back.png
Caption "t: a new task, due when you type, or whenever"
Type "t"
Wait+Screen /New task/
Sleep 500ms
Type@90ms "Book the canteen"
Tab
Type@90ms "tomorrow 17:00"
Sleep 1s
Screenshot target/screens/tasks-5-new.png
Enter
Wait+Screen /Added Book the canteen/
Sleep 2s
Screenshot target/screens/tasks-6-added.png
