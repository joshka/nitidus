# Trying themes on the open mailbox, and keeping one. Only dark ones: betamax draws cells in the
# background nitidus gives the terminal in its own theme, which leaves the rows of a light list dark.
Output target/screens/themes.gif
Set Shell "bash"
Set Columns 130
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
Sleep 1s
Show
Sleep 600ms
Caption "P: pick a theme; each is tried on as it is highlighted, here by typing"
Type "P"
Wait+Screen /catppuccin-latte/
Sleep 1s
Screenshot target/screens/themes-1-open.png
Type@150ms "catp"
Sleep 1.1s
Screenshot target/screens/themes-2-catppuccin.png
Ctrl+U
Type@150ms "gruv"
Sleep 1.1s
Screenshot target/screens/themes-3-gruvbox.png
Ctrl+U
Type@150ms "nord"
Sleep 1.1s
Screenshot target/screens/themes-4-nord.png
Caption "esc: back to how it was"
Escape
Sleep 1s
Screenshot target/screens/themes-5-back.png
Caption "enter: keep it, in the settings file"
Type "P"
Sleep 400ms
Type@150ms "gruv"
Enter
Wait+Screen /Theme: gruvbox/
Sleep 1.5s
Screenshot target/screens/themes-6-kept.png
