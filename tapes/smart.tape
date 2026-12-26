# One key for what the message wants: copy a code, open the PR, unsubscribe.
Output target/screens/smart.gif
Set Shell "bash"
Set Columns 150
Set Rows 38
Set FontSize 15
Set Padding 0
Set Theme "TokyoNight"
Set KeyboardOverlay Keys
Set KeyboardOverlayLocation CaptionRow

Hide
Type "clear && mkdir -p target/shim && ln -sf /usr/bin/true target/shim/open && PATH=$PWD/target/shim:$PATH ./target/debug/nitidus --account work demo"
Enter
Wait+Screen /Nightly build passed/
Sleep 600ms
Show
Sleep 1s
Caption "The header offers what this mail is for"
Screenshot target/screens/smart-1-pr.png
Sleep 1.5s
Caption "A sign-in code: . copies it"
Type@350ms "jj"
Sleep 700ms
Type@350ms "."
Sleep 700ms
Screenshot target/screens/smart-2-code.png
Sleep 1.5s
Caption "A newsletter: U unsubscribes, after asking"
Type "/"
Type "digest"
Enter
Wait+Screen /five tools/
Sleep 700ms
Type@350ms "U"
Sleep 700ms
Screenshot target/screens/smart-3-unsubscribe.png
Sleep 1.5s
