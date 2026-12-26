# Making a rule from a message, and running it on what is already here.
Output target/screens/rules.gif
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
Type@400ms "jjjj"
Sleep 600ms
Type "M"
Wait+Screen /which messages/
Down
Down
Sleep 700ms
Screenshot target/screens/rules-1-match.png
Sleep 700ms
Enter
Wait+Screen /do what/
Sleep 1s
Screenshot target/screens/rules-2-do.png
Enter
Wait+Screen /Run this rule/
Sleep 1s
Screenshot target/screens/rules-3-run.png
Type "y"
Wait+Screen /Done with/
Sleep 1s
Screenshot target/screens/rules-4-done.png
Type "u"
Wait+Screen /Put back/
Sleep 1500ms
Screenshot target/screens/rules-5-undone.png
