# Reporting spam, and taking a report back from the spam mailbox.
Output target/screens/spam.gif
Set Shell "bash"
Set Columns 150
Set Rows 26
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
Caption "!: report spam"
Type@350ms "!"
Wait+Screen /Reported as spam/
Sleep 700ms
Screenshot target/screens/spam-1-reported.png
Sleep 6s
Caption "g j: go to the spam mailbox"
Type@350ms "gj"
Wait+Screen /You have WON/
Sleep 700ms
Screenshot target/screens/spam-2-mailbox.png
Sleep 1s
Caption "!: not spam, so back to the inbox"
Type@350ms "!"
Wait+Screen /Not spam/
Sleep 700ms
Screenshot target/screens/spam-3-back.png
Sleep 1.5s
