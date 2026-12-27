Output target/screens/pictures.mp4
Set Shell "bash"
Set Preset Bare
Set Columns 120
Set Rows 34
Set FontSize 17
Set Padding 12
Set Theme "TokyoNight"
Set KeyboardOverlay Keys
Hide
Type@1ms "clear && ./target/debug/nitidus --account work demo"
Enter
Wait+Screen /Nightly build passed/
Type "/Terminal Digest"
Enter
Wait+Screen /Small tools, big wins/
Type "W"
Sleep 1.5s
Show
Sleep 2.5s
Type ","
Sleep 2s
Screenshot target/screens/pictures.png
Sleep 1.5s
Type@400ms "JJJJ"
Sleep 2.5s
