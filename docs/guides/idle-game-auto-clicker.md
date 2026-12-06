# An auto clicker for idle games

Idle and clicker games ask for two things: a lot of clicks, and buying the next
upgrade the moment you can afford it. An ordinary auto clicker does the first.
Macronaut also does the second, because it reacts to the screen.

## Click, click, click

Open the **Auto-clicker** panel and point it at the big button, at whatever
speed the game allows. **F8**
starts and stops, **Esc** stops anything.

## Buy the upgrade when it lights up

1. Open the **Auto-clicker** example from the library: it is one **Auto-Click**
   step. Give it a click limit, say 200 clicks.
2. Add a **Loop** set to **Forever** and wire the Auto-Click step into its body.
3. Then a **Detect** step looking for an image: press **Capture…** and drag a box
   around the upgrade button *in its available state*.
4. Tick **Click the image when it appears** and set **Give up after** to a
   second, so the loop goes back to clicking when you cannot afford it yet.

The script clicks, checks for the upgrade, buys it if it is there, and clicks on.

## Tips

- Set a **search area** around the shop so the check is quick.
- Capture the bright, buyable version of the button, not the greyed one.
- Browser games: keep the zoom level the same as when you captured.

## Rules

Single-player idle games are fair game. Online games with leaderboards may ban
automation: read their rules first.

## Download

[Download Macronaut for Windows](https://github.com/gtjevptje/Macronaut/releases/latest)
— free, open source (GPL v3), no account, no advertising.

Also: [auto clicker with image recognition](image-recognition-auto-clicker.md) ·
[Minecraft auto clicker](minecraft-auto-clicker.md)
