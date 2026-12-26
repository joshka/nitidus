# A newsletter's HTML as text: headings, bold, lists, code and numbered links.
Output target/screens/html.gif
Set Shell "bash"
Set Columns 150
Set Rows 44
Set FontSize 15
Set Padding 0
Set Theme "TokyoNight"

Hide
Type "clear && ./target/debug/nitidus --account work demo"
Enter
Wait+Screen /Nightly build passed/
Type "/"
Type "Terminal Digest"
Enter
Wait+Screen /Small tools, big wins/
Sleep 600ms
Show
Sleep 1s
Screenshot target/screens/html-1-below.png
Type "W"
Sleep 1s
Screenshot target/screens/html-2-beside.png
Sleep 1.5s
