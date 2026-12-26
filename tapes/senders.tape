# Sending from another of one's addresses, and a reply going out from the one written to.
Output target/screens/senders.gif
Set Shell "bash"
Set Columns 140
Set Rows 34
Set FontSize 15
Set Padding 0
Set Theme "TokyoNight"
Set KeyboardOverlay Keys
Set KeyboardOverlayLocation CaptionRow

Hide
Type "clear; printf '[senders]\ndemo = [\"rae@club.test\", \"The Shop <shop@club.test>\"]\n' > target/screens/senders.toml; EDITOR=true ./target/debug/nitidus --settings target/screens/senders.toml demo"
Enter
Wait+Screen /Ada Lovelace/
Sleep 600ms
Show
Caption "A new message, here to one of my own other addresses"
Type "c"
Wait+Screen /New message to/
Type@60ms "rae@club.test"
Enter
Wait+Screen /send later/
Sleep 1s
Screenshot target/screens/senders-1-review.png
Caption "f: pick the address it goes out from"
Type "f"
Wait+Screen /Send from/
Sleep 1s
Screenshot target/screens/senders-2-pick.png
Down
Sleep 300ms
Down
Sleep 500ms
Enter
Sleep 1s
Screenshot target/screens/senders-3-picked.png
Hide
# The demo's server delivers only to rae@nitidus.test.
Type "b"
Wait+Screen /Bcc/
Type "rae@nitidus.test"
Enter
Sleep 300ms
Type "s"
Sleep 6500ms
Ctrl+R
Wait+Screen@15s /The Shop/
Type "gg"
Sleep 1s
Show
Caption "It arrives, sent to rae@club.test"
Sleep 1.5s
Screenshot target/screens/senders-4-arrived.png
Caption "r: the reply goes out from that address by itself"
Type "r"
Wait+Screen /send later/
Sleep 1.5s
Screenshot target/screens/senders-5-reply.png
