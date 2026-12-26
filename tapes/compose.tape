Output target/screens/compose.mp4
Output target/screens/compose.gif
Set Shell "bash"
Set Width 1500
Set Height 820
Set FontSize 15
Set Padding 0
Set Theme "TokyoNight"
Set KeyboardOverlay Keys
Set TypingSpeed 60ms

Hide
Type "clear && export EDITOR=\"vim -Nu NONE\" NITIDUS_DOWNLOADS=target/screens/dl && mkdir -p target/screens/dl && ./target/debug/nitidus demo"
Enter
Wait+Screen /Ada Lovelace/
Sleep 600ms
Show
Sleep 800ms

Type "c"
Wait+Screen /New message to/
Sleep 500ms
Type@150ms "love"
Wait+Screen /Ada Lovelace  ada/
Sleep 1s
Screenshot target/screens/compose-to.png
Ctrl+U
Type "rae@nitidus.test"
Enter
Wait+Screen /Subject:/
Sleep 500ms
Type ":5"
Enter
Type "A"
Type "Hello from nitidus"
Escape
Type ":7"
Enter
Type "i"
Type "The manifest is attached. Sent through himalaya 3, to myself."
Escape
Sleep 600ms
Screenshot target/screens/compose-editor.png
Type ":wq"
Enter
Wait+Screen /New message/
Sleep 900ms
Type "s"
Wait+Screen /speaks of an attachment/
Sleep 1.2s
Screenshot target/screens/compose-forgotten.png
Type "n"
Sleep 400ms
Type "a"
Sleep 300ms
Type "Cargo.toml"
Sleep 400ms
Screenshot target/screens/compose-attach.png
Enter
Sleep 900ms
Screenshot target/screens/compose-review.png
Type "s"
Wait+Screen@20s /Message sent/
Sleep 900ms
Ctrl+R
Wait+Screen /Hello from nitidus/
Sleep 1.2s
Screenshot target/screens/compose-delivered.png
Type@400ms "jjjjj"
Sleep 500ms
Type "r"
Wait+Screen /Subject: Re:/
Sleep 500ms
Type "/^>"
Enter
Type "O"
Type "Yes! Count me in. I'll bring the good snacks."
Enter
Escape
Type ":wq"
Enter
Wait+Screen /Reply/
Sleep 1.2s
Screenshot target/screens/compose-reply.png
Type "s"
Wait+Screen /Message sent/
Sleep 1.5s
Screenshot target/screens/compose-answered.png
Type "q"
