# Started without --config beside a config from an older Himalaya; then with only the older one.
Output target/screens/old-config.gif
Set Shell "bash"
Set Columns 130
Set Rows 36
Set FontSize 16
Set Padding 8
Set Theme "TokyoNight"

Hide
Type "n=$PWD/target/debug/nitidus; d=$PWD/target/screens/old-config; rm -rf $d; mkdir -p $d/.config/himalaya $d/Library/Application\ Support/himalaya; "
Type "$n demo --dir $d/mail --setup-only > /dev/null; cp $d/mail/config.toml $d/.config/himalaya/; "
Type "printf '[accounts.demo]\ndefault = true\nbackend.type = \047imap\047\n' > $d/Library/Application\ Support/himalaya/config.toml; "
Type "unset XDG_CONFIG_HOME XDG_DATA_HOME; export HOME=$d; cd $d; clear"
Enter
Sleep 2s
Type "$n"
Enter
Show
Wait+Screen@15s /INBOX/
Sleep 2s
Screenshot target/screens/old-config-1-opens.png
Hide
Type "q"
Sleep 1s
Type "rm -r .config .local; clear; $n"
Enter
Show
Wait+Screen@15s /Couldn.t load mail/
Sleep 1s
Screenshot target/screens/old-config-2-only-old.png
