# The address book: completing recipients from it, and looking someone up.
Output target/screens/contacts.gif
Set Shell "bash"
Set Columns 140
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
Sleep 1500ms
Show
Sleep 600ms
Caption "A new message: contacts complete by name, though never written to"
Type "c"
Wait+Screen /New message to/
Type@150ms "kath"
Wait+Screen /Katherine Johnson/
Sleep 1.2s
Screenshot target/screens/contacts-1-name.png
Tab
Sleep 500ms
Caption "or by nickname or organization"
Type@150ms "navy"
Wait+Screen /Grace Hopper  grace/
Sleep 1.2s
Screenshot target/screens/contacts-2-organization.png
Escape
Sleep 500ms
Caption "ctrl-k: look someone up"
Ctrl+K
Wait+Screen /Find a command/
Type@150ms "liskov"
Wait+Screen /Look up Barbara Liskov/
Sleep 1.2s
Screenshot target/screens/contacts-3-look-up.png
Ctrl+U
Caption "or go through the address book, starting at the sender"
Type@150ms "contacts"
Sleep 500ms
Enter
Wait+Screen /Alan Turing/
Sleep 1.2s
Screenshot target/screens/contacts-4-list.png
Caption "What can be done: write, find their mail, copy a number"
Enter
Wait+Screen /Copy \+44/
Sleep 1.5s
Screenshot target/screens/contacts-5-one.png
