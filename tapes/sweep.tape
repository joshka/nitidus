# Mark everything like the selected message, then act on it.
Output target/screens/sweep.gif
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
Type@200ms "jjjj"
Sleep 700ms
Caption "*: what is like this one?"
Type@350ms "*"
Sleep 700ms
Screenshot target/screens/sweep-1-pick.png
Sleep 1.5s
Caption "Enter marks them"
Enter
Sleep 700ms
Screenshot target/screens/sweep-2-marked.png
Sleep 1.5s
Caption "a archives the lot"
Type@350ms "a"
Sleep 700ms
Screenshot target/screens/sweep-3-archived.png
Sleep 1.5s
