# A search narrowing as it is typed, the mouse, and settings taken up while running.
Output target/screens/settings.gif
Set Shell "bash"
Set Columns 130
Set Rows 36
Set FontSize 16
Set Padding 8
Set Theme "TokyoNight"

Hide
Type "rm -f target/screens/settings.toml; (sleep 14; printf '[list]\nreader = \"beside\"\n\n[keys]\narchive = \"e\"\n\n[[views]]\nname = \"Priya\"\nquery = \"from:priya\"\n' > target/screens/settings.toml) & clear && ./target/debug/nitidus --settings target/screens/settings.toml --account work demo"
Enter
Wait+Screen /Parcel Post/
Sleep 1s
Show
Type "/"
Type@180ms "priya"
Wait+Screen /INBOX {2}4/
Sleep 900ms
Screenshot target/screens/settings-1-search.png
Escape
Sleep 500ms
MouseMove 60 8 duration: 500ms
MouseClick 60 8
Sleep 700ms
Screenshot+Mouse target/screens/settings-2-mouse.png
Wait+Screen@25s /Settings read again/
Sleep 1500ms
Screenshot target/screens/settings-3-reloaded.png
MouseMove 8 12 duration: 500ms
MouseClick 8 12
Wait+Screen /⌕ +from:priya/
Sleep 1500ms
Screenshot target/screens/settings-4-view.png
