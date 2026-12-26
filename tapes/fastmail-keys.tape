# Fastmail's keys, chosen in the settings. Hints, help and chips follow them.
Output target/screens/fastmail-keys.gif
Set Shell "bash"
Set Columns 150
Set Rows 36
Set FontSize 15
Set Padding 0
Set Theme "TokyoNight"
Set KeyboardOverlay Keys
Set KeyboardOverlayLocation CaptionRow

Hide
Type "clear && printf 'key-style = \"fastmail\"\n' > target/screens/fastmail.toml && ./target/debug/nitidus --settings target/screens/fastmail.toml --account work demo"
Enter
Wait+Screen /Nightly build passed/
Sleep 600ms
Show
Caption "The hints and chips show Fastmail's keys"
Sleep 1.5s
Screenshot target/screens/fastmail-keys-1-start.png
Caption "y archives, z takes it back"
Type@350ms "y"
Wait+Screen /Archived/
Sleep 1s
Screenshot target/screens/fastmail-keys-2-archived.png
Type@350ms "z"
Wait+Screen /24 · /
Sleep 1s
Caption "o opens; j goes to the next message"
Type@600ms "oj"
Sleep 1s
Screenshot target/screens/fastmail-keys-3-next.png
Caption "? shows every key"
Type@350ms "?"
Wait+Screen /Move around/
Sleep 700ms
Screenshot target/screens/fastmail-keys-4-help.png
Sleep 2s
