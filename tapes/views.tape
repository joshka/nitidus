# Saved searches in the sidebar, with counts.
Output target/screens/views.gif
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
Caption "Views under the mailboxes, each counted"
Screenshot target/screens/views-1-sidebar.png
Sleep 1.5s
Caption "Move down to Failing CI"
Type@350ms "h"
Sleep 700ms
Type@250ms "jjjjjjjj"
Sleep 700ms
Screenshot target/screens/views-2-failing.png
Sleep 1.5s
Caption "Search, then v: keep it as a view"
Type "gg"
Sleep 500ms
Type "/"

Type "from:dependabot"
Enter
Wait+Screen /from:dependabot/
Sleep 700ms
Type@350ms "v"
Sleep 700ms
Type "Dep bumps"
Enter
Sleep 700ms
Screenshot target/screens/views-3-saved.png
Sleep 1.5s
