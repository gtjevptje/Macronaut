# A free mouse jiggler for Windows

Windows locks the screen, a download stops when the PC sleeps, a presentation
goes dark. A mouse jiggler moves the pointer a tiny bit every so often so
Windows sees activity. Macronaut does it with a short script, and one key
stops it.

## Set it up (about a minute)

1. Open **Advanced** and add a **Loop**, set to **Forever**.
2. Inside it, add a **Move** step to a spot on the screen.
3. Add a **Wait** step of 60 seconds.
4. Add a second **Move** step one pixel away from the first.
5. Add another **Wait** of 60 seconds.

Press **Play**. **F8** or **Esc** stops it, and the mouse is yours again.

## Choosing the spot

Pick an empty part of the desktop, so a move never lands on a button by
accident. A move does not click: nothing is pressed, only the pointer shifts.

## Honest notes

- This keeps your own PC awake. It does not make you look busy to software that
  tracks what you actually do, and using it to fake work hours can break your
  employer's rules.
- If all you need is a PC that never sleeps, Windows' own power settings do that
  too. A jiggler is for the times you cannot or do not want to change them.

## Download

[Download Macronaut for Windows](https://github.com/gtjevptje/Macronaut/releases/latest)
— free, open source (GPL v3), no account, no advertising.

Also: [auto clicker](https://gtjevptje.github.io/Macronaut/auto-clicker.html) ·
[macro recorder](macro-recorder.md)
