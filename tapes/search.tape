Output target/screens/search.mp4
Source "shared/letter.tape"
Show
Sleep 1s
Type "\\"
Wait+Screen "All mailboxes"
Sleep 600ms
Type@150ms "from:ada"
Sleep 800ms
Enter
Sleep 1.5s
Type@500ms "j"
Wait+Screen "Row 4"
Sleep 1s
Screenshot target/screens/search.png
Sleep 2s
