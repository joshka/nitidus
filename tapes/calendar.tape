# The calendar: where an invitation falls, what is coming up, and making and changing events.
Output target/screens/calendar.gif
Output target/screens/calendar.mp4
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
Type "/invitation"
Enter
Wait+Screen /Clash/
Sleep 600ms
Show
Caption "An invitation shows what it clashes with, and the rest of that day"
Sleep 2.5s
Screenshot target/screens/calendar-1-clash.png
Caption "g c: what is coming up, across all calendars"
Type@350ms "gc"
Wait+Screen /Coming up/
Sleep 2s
Screenshot target/screens/calendar-2-agenda.png
Caption "n: a new event, with the time typed as you would say it"
Type@350ms "n"
Wait+Screen /New event/
Sleep 500ms
Type@90ms "Coffee with Grace"
Tab
Ctrl+U
Type@90ms "tomorrow 15:00"
Tab
Type@90ms "Canteen"
Sleep 1s
Screenshot target/screens/calendar-3-new.png
Enter
Wait+Screen /Coffee with Grace/
Sleep 1.5s
Screenshot target/screens/calendar-4-made.png
Caption "enter: change it"
Enter
Wait+Screen /Title/
Sleep 500ms
Tab
Ctrl+U
Type@90ms "tomorrow 16:00"
Sleep 800ms
Screenshot target/screens/calendar-5-change.png
Enter
Wait+Screen /16:00/
Sleep 1.5s
Screenshot target/screens/calendar-6-changed.png
Caption "d: delete it"
Type@350ms "d"
Sleep 1.5s
Screenshot target/screens/calendar-7-delete.png
