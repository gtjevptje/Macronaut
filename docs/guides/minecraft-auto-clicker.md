# An auto clicker for Minecraft: AFK fishing, farms and held clicks

Minecraft has a few jobs that are just holding or repeating a mouse button:
an AFK fish farm, a mob grinder, mining a cobblestone generator. Macronaut does
them on Windows with a short script, and one key stops it.

## Hold right-click (AFK fishing)

1. On the canvas, add a **Loop** set to **Forever**.
2. Inside it, add a **Click** step, button **Right**, set **Press** to **Hold**
   and **Hold for** to 60 seconds.

Aim at the water, press **F8**, and leave it. **Esc** stops it and lets go of
the button.

## Repeat left-click (mob farm)

Use the **Auto-clicker** panel: button **Left**, a speed such as 1 click per second (a
sword's cooldown makes faster clicks pointless). Add a click limit if you want
it to stop by itself.

## Hold left-click (mining)

Same as fishing, with the **Left** button.

## If nothing happens in the game

Minecraft usually takes ordinary clicks. If it does not, change the input mode
in Settings to **SendInput scancodes** and try again.

## Servers

Single-player worlds and your own Realm are yours. Many multiplayer servers ban
auto clickers or AFK farming: read the server's rules first.

## Download

[Download Macronaut for Windows](https://github.com/gtjevptje/Macronaut/releases/latest)
— free, open source (GPL v3), no account, no advertising.

Also: [auto clicker](https://gtjevptje.github.io/Macronaut/auto-clicker.html) ·
[idle game auto clicker](idle-game-auto-clicker.md)
