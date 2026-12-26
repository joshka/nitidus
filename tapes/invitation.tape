# An invitation shows its event, and is answered with two keys.
Output target/screens/invitation.gif
Set Shell "bash"
Set Columns 150
Set Rows 36
Set FontSize 15
Set Padding 0
Set Theme "TokyoNight"
Set KeyboardOverlay Keys
Set KeyboardOverlayLocation CaptionRow

Hide
Type "clear && ./target/debug/nitidus demo"
Enter
Wait+Screen /Ada Lovelace/
Type "/invitation"
Enter
Wait+Screen /Room 4/
Sleep 600ms
Show
Caption "The event, in your own time zone"
Sleep 700ms
Screenshot target/screens/invitation-1-event.png
Sleep 1.5s
Caption ".: answer it"
Type@350ms "."
Wait+Screen /Are you coming/
Sleep 700ms
Screenshot target/screens/invitation-2-asked.png
Sleep 1s
Caption "y: yes, with five seconds to undo"
Type@350ms "y"
Sleep 700ms
Screenshot target/screens/invitation-3-sent.png
Sleep 1.2s
Caption "u: take it back, to add a few words"
Type@350ms "u"
Wait+Screen /Accepted: Design review/
Sleep 700ms
Screenshot target/screens/invitation-4-back.png
Sleep 1.5s
