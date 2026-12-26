# Notification subjects tidied: source, outcome and number stand out.
Output target/screens/subjects.gif
Set Shell "bash"
Set Columns 150
Set Rows 38
Set FontSize 15
Set Padding 0
Set Theme "TokyoNight"
Set KeyboardOverlay Keys
Set KeyboardOverlayLocation CaptionRow

Hide
Type "clear && ./target/debug/nitidus --account work demo"
Enter
Wait+Screen /Nightly build passed/
Sleep 600ms
Show
Sleep 1s
Caption "CI and pull request subjects, tidied"
Screenshot target/screens/subjects-1-tidy.png
Sleep 1.5s
Caption "C: the same, one line each"
Type@350ms "C"
Sleep 700ms
Screenshot target/screens/subjects-2-compact.png
Sleep 1.5s
Caption "t: subjects as sent"
Type@350ms "t"
Sleep 700ms
Screenshot target/screens/subjects-3-raw.png
Sleep 1.5s
