# Replying from under the message, without an editor.
Output target/screens/quick-reply.gif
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
Type "jj"
Wait+Screen /Hi Rae|Compiler meeting/
Sleep 600ms
Show
Sleep 1s
Caption "Q: reply right here"
Type@350ms "Q"
Wait+Screen /Reply to/
Type@60ms "Friday works for me. I'll bring the test results."
Sleep 700ms
Screenshot target/screens/quick-reply-1-typed.png
Sleep 700ms
Caption "ctrl-s: send, with five seconds to undo"
Ctrl+S
Sleep 700ms
Screenshot target/screens/quick-reply-2-sent.png
Sleep 1.2s
Caption "u: take it back, quote included"
Type@350ms "u"
Wait+Screen /Friday works/
Sleep 700ms
Screenshot target/screens/quick-reply-3-back.png
Sleep 1.5s
