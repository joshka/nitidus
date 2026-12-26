# Every idea together: the work inbox, triaged.
Output target/screens/all.gif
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
Wait+Screen /Parcel Post/
Sleep 600ms
Show
Sleep 1s
Caption "The work inbox: 21 messages in 13 rows"
Screenshot target/screens/all-1-start.png
Sleep 1.5s
Caption "z: open a bundle"
Type@350ms "j"
Sleep 700ms
Type@350ms "z"
Sleep 700ms
Screenshot target/screens/all-2-bundle.png
Sleep 1.5s
Type@350ms "z"
Sleep 700ms
Caption "a: archive the whole bundle, u: take it back"
Type@350ms "a"
Sleep 700ms
Screenshot target/screens/all-3-archived.png
Sleep 1.5s
Type@350ms "u"
Sleep 700ms
Caption ". copies the sign-in code"
Type@350ms "j"
Sleep 700ms
Type@350ms "."
Sleep 700ms
Screenshot target/screens/all-4-code.png
Sleep 1.5s
Caption "*: everything like this"
Type@350ms "jj"
Sleep 700ms
Type@350ms "*"
Sleep 700ms
Screenshot target/screens/all-5-alike.png
Sleep 1.5s
Escape
Sleep 700ms
Caption "g 4: the failing CI view"
Type@350ms "g"
Sleep 700ms
Screenshot target/screens/all-6-go.png
Sleep 1.5s
Type@350ms "4"
Sleep 700ms
Screenshot target/screens/all-7-failing.png
Sleep 1.5s
Caption "i: finish the inbox one at a time"
Type@350ms "g"
Sleep 700ms
Type@350ms "i"
Sleep 700ms
Type@350ms "i"
Sleep 700ms
Type@350ms "a"
Sleep 700ms
Type@350ms "a"
Sleep 700ms
Screenshot target/screens/all-8-focus.png
Sleep 1.5s
