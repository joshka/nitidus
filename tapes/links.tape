# Numbered links in the reader; the number opens one.
Output target/screens/links.gif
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
Caption "Each link is short and numbered"
Type@350ms "j"
Sleep 700ms
Screenshot target/screens/links-1-numbered.png
Sleep 1.5s
Caption "1: open the first"
Type@350ms "1"
Sleep 700ms
Screenshot target/screens/links-2-opened.png
Sleep 1.5s
Caption "HTML mail loses its [text][1] footnotes"
Type@350ms "A"
Sleep 700ms
Type "demo"
Enter
Wait+Screen /Ada Lovelace/
Sleep 700ms
Type "/"
Type "weekly"
Enter
Wait+Screen /beat box/
Sleep 700ms
Screenshot target/screens/links-3-html.png
Sleep 1.5s
