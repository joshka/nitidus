# Conversations and bots folded into one row each.
Output target/screens/bundles.gif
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
Caption "21 messages, most of them from bots"
Caption "b: fold each conversation and each bot"
Type@350ms "b"
Sleep 700ms
Screenshot target/screens/bundles-1-folded.png
Sleep 1.5s
Caption "z: look inside one"
Type@350ms "j"
Sleep 700ms
Type@350ms "z"
Sleep 700ms
Screenshot target/screens/bundles-2-open.png
Sleep 1.5s
Type@350ms "z"
Sleep 700ms
Caption "a archives the whole bundle"
Type@350ms "a"
Sleep 700ms
Screenshot target/screens/bundles-3-archived.png
Sleep 1.5s
