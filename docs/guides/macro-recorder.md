# A free macro recorder for Windows 10 and 11

Record what you do with the mouse and keyboard once, and let Windows do it again
as often as you like. Most free macro recorders stop there: if one click lands
in the wrong place, you record the whole thing again. Macronaut turns the
recording into a list of steps you can fix one at a time.

## Record a macro

1. Open Macronaut and press **Record**.
2. Do the task once: clicks, typing, key presses, scrolling.
3. Press **F8** (or **Esc**) to stop. The steps land on the canvas; press **Save** to keep them as a script.
4. Press **Play** to run it. Put it inside a **Loop** to run it more than once.

## Fix one step instead of recording again

Every click, key and pause is a step on the canvas. Double-click a step to change it: move a click, change a key, shorten a
wait that was only you hesitating. Delete the steps you did not mean to record.

## Make it survive a moving window

A recording replays positions. When a window opens somewhere else, the click
misses. Replace that one click with a **Detect** step: Macronaut reacts to the
screen, waits until the button appears and clicks it where it actually is. See
[auto clicker with image recognition](image-recognition-auto-clicker.md).

## Good to know

- **F8** starts and stops, **Esc** stops anything.
- Each saved script can get its own launcher key.
- One portable .exe of about 17 MB with nothing to install, or an installer if
  you prefer. No account.

## Download

[Download Macronaut for Windows](https://github.com/gtjevptje/Macronaut/releases/latest)
— free, open source (GPL v3), no account, no advertising.

Also: [TinyTask alternative](https://gtjevptje.github.io/Macronaut/tinytask-alternative.html) ·
[auto key presser](auto-key-presser.md)
