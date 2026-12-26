# Hiding a message until later, finding it again, and typing a time.
Output target/screens/later.gif
Set Shell "bash"
Set Columns 130
Set Rows 36
Set FontSize 16
Set Padding 8
Set Theme "TokyoNight"

Hide
Type "clear && ./target/debug/nitidus --account work demo"
Enter
Wait+Screen /Parcel Post/
Sleep 1500ms
Show
Sleep 1s
Type@400ms "jjj"
Sleep 600ms
Type "w"
Wait+Screen /Hide until/
Sleep 1s
Screenshot target/screens/later-1-when.png
Down
Sleep 500ms
Enter
Wait+Screen /u to undo/
Sleep 1s
Screenshot target/screens/later-2-hidden.png
Sleep 1s
Type "w"
Wait+Screen /Hide until/
Type@80ms "another"
Enter
Wait+Screen /When/
Type@80ms "fri 14:00"
Sleep 600ms
Screenshot target/screens/later-3-typed.png
Enter
Wait+Screen /Fri.*14:00/
Sleep 1s
Type "g"
Wait+Screen /Later/
Sleep 500ms
Type "1"
Wait+Screen /Coming up/
Sleep 1s
Screenshot target/screens/later-4-view.png
Sleep 1s
Type "w"
Wait+Screen /Back in the list/
Sleep 1500ms
