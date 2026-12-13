# Troubleshooting

Back to the [manual home](README.md).

## Windows protected your PC

When you first run `Macronaut.exe` or the installer, Windows may show a blue **"Windows protected your PC"** window.

1. Click **More info**.
2. Click **Run anyway**.

Why: SmartScreen warns about any new program it has not seen often before. Macronaut is not code-signed yet. Your antivirus may also be wary of any program that sends keystrokes, because that is exactly what Macronaut is for. If you would rather not take it on trust, the source code is public and you can build the app yourself from it.

## The game ignores my clicks or keys

Work down this list:

1. **Switch the input backend.** In **Settings & Stats**, **Typing**, **Input backend**: try **SendInput scancodes — raw-input games**, then **Interception driver — games that block injection**. See [Input modes](input-modes.md).
2. **Leave the cursor glide on.** **Settings & Stats**, **Mouse**, **Move the cursor to the target instead of jumping**. A pointer that appears on a button without approaching it can leave hover effects unfired.
3. **Lengthen the key hold.** **Key hold time** under **Typing** (try 80 to 100 ms). Games read input once a frame and miss instant taps.
4. **Text does not arrive?** On the **Type text** step, set **Send as** to **Key presses**. Wrong letters? Set **Typing layout** to **QWERTY (US)** in Settings, or **Send as** to **Characters**.
5. **Run as administrator.** If the game runs as administrator, start Macronaut as administrator too, so Windows lets it see your hotkeys.
6. **Check the window is in front.** A script clicks what is on screen. Use **Auto-pause on focus loss** (Settings, **Safety**) so it does not click your desktop by mistake.
7. **Try slower.** A click per millisecond is more than most programs can take. Raise the interval.

Some online games ban automation. Use Macronaut within the rules of whatever you run it against.

## Detect does not find my image

- Press **Test match** in the Detect editor. It tells you how close the match is.
- **Lower the Match confidence** a little (0.7, say).
- **Recapture a smaller, distinctive piece**: a logo or an icon with an edge, not a plain-coloured block or a stretch with a moving background.
- **Capture it in the same state** you want to click (hover, dark theme, enabled).
- **Set a Search area** so it does not search every monitor.
- Is the window visible? A covered or minimised window shows nothing.
- Moved the image file? Detect remembers the path. Recapture, or put the file back.
- Different Windows display scaling or a different monitor from the one you captured on? Macronaut tries several sizes, but not every scaling pair; recapture on the machine that runs the script.

## Detect does not find my text

- Press **Test text**. It shows what was read, word by word.
- Set a **Search area** around just the words. Small text on a big screen is hard for OCR.
- Keep **Tolerate minor OCR misreads** on, and lower **Min. confidence** a little.
- If it says no text recognition is available, add an English language pack in Windows Settings (Time and language, Language and region).

## Detect does not see the pixel colour

- Use **Pick pixel** instead of typing coordinates.
- Raise **± tolerance** a little. Gradients and anti-aliasing shift colours.
- A moved window moves the pixel. Pixel checks use fixed screen positions.

## My hotkey does nothing

- Check **Settings & Stats**, **Hotkeys**: the key shown and **Apply hotkeys** pressed.
- Another program may be using the same key. Try F13 to F24 or a combination.
- If the program in front runs as administrator, run Macronaut as administrator too.
- During a recording the start/stop hotkey is paused on purpose.
- Gaming keyboards: macro keys (G1, G2…) often send an ordinary key; see [Hotkeys](hotkeys.md#macro-keys-g1-g2-and-so-on).

## It will not stop

- **Esc** is the panic key and always aborts (unless you turned it off in **Safety**, **Failsafe**).
- **F8**, or **Stop** in the auto-clicker, or the **Stop** that replaces **Play** while a script runs.
- The tray icon menu has **Stop** too.
- Use a stop condition: **Stop after**, a click count, or a loop count.

## A script clicks in the wrong place

- Coordinates are desktop pixels. A moved or resized window moves its content. Use [Detect](detect.md) to click what you see instead.
- Use **Pick position** rather than typing.
- Multi-monitor and negative coordinates are supported, so a second monitor to the left shows negative X.

## Updates

- **Settings & Stats**, **Updates**, **Check now** looks for a new version. If it says you are up to date, you are.
- Updates download in the background (if enabled), are verified, and install when you press **Install and restart**.
- If an update fails, download the latest version from the [releases page](https://github.com/gtjevptje/Macronaut/releases/latest): `Macronaut.exe` to replace the old file, or the installer, which updates an installed copy in place. Your scripts live in `%USERPROFILE%\.macronaut` and are not touched.
- No internet, or you turned the check off: Macronaut simply never updates; everything else works.

## I lost my script

- On the next start, Macronaut offers to reopen an unsaved script (**Unsaved script**).
- Deleted scripts go to `%USERPROFILE%\.macronaut\_deleted`, not into the void.

## Still stuck

Use the **Feedback** button in the title bar, or **Report a problem** in **Settings & Stats**, **About**. It is made by one person, so replies are not instant.
