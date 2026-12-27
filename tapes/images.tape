# Images in HTML mail: one sent along is drawn at once, one on the web only when asked for.
Output target/screens/images.gif
Output target/screens/images.mp4
Set Shell "bash"
Set Columns 150
Set Rows 50
Set FontSize 15
Set Padding 0
Set Theme "TokyoNight"
Set KeyboardOverlay Keys

Hide
Type "clear && ./target/debug/nitidus --account work demo"
Enter
Wait+Screen /Nightly build passed/
Type "/"
Type "Terminal Digest"
Enter
Wait+Screen /Small tools, big wins/
Type "W"
Sleep 1.5s
Show
Caption "An image that came with the message is drawn in place"
Sleep 2.5s
Screenshot target/screens/images-1-embedded.png
Caption "The logo is on the web: loading it is up to you"
Type ","
Sleep 2s
Screenshot target/screens/images-2-loaded.png
Caption "Images scroll with the text"
Type "J"
Sleep 400ms
Type "J"
Sleep 400ms
Type "J"
Sleep 400ms
Type "J"
Sleep 1s
Screenshot target/screens/images-3-scrolled.png
Caption "They make way for a panel, and come back"
Type "?"
Sleep 1.5s
Screenshot target/screens/images-4-panel.png
Escape
Sleep 1.5s
Screenshot target/screens/images-5-back.png
