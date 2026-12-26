# Accounts read from nitidus's own settings, and one added while running.
Output target/screens/accounts.gif
Set Shell "bash"
Set Columns 130
Set Rows 36
Set FontSize 16
Set Padding 8
Set Theme "TokyoNight"

Hide
Type "d=$PWD/target/screens/accounts; rm -rf $d; mkdir -p $d; export XDG_DATA_HOME=$d/data; ./target/debug/nitidus demo --dir $d/mail --setup-only > /dev/null; sed '/accounts.work/,$d' $d/mail/config.toml > $d/nitidus.toml; clear"
Enter
Sleep 2s
Show
Type "grep -v alias target/screens/accounts/nitidus.toml"
Enter
Sleep 2500ms
Screenshot target/screens/accounts-1-file.png
Type "(sleep 6; cp $d/mail/config.toml $d/nitidus.toml) & clear; ./target/debug/nitidus --settings $d/nitidus.toml"
Enter
Wait+Screen@15s /INBOX/
Sleep 1500ms
Screenshot target/screens/accounts-2-open.png
Wait+Screen@20s /Settings read again/
Sleep 1s
Type "A"
Wait+Screen /Switch account/
Sleep 1500ms
Screenshot target/screens/accounts-3-added.png
Type "work"
Sleep 800ms
Enter
Wait+Screen /Switched to work/
Sleep 1500ms
Screenshot target/screens/accounts-4-work.png
