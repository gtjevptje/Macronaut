# Getting started

Back to the [manual home](README.md).

## What you need

Windows 10 or 11, 64-bit. Nothing else: no account, no extra software.

## Install

The [latest release](https://github.com/gtjevptje/Macronaut/releases/latest) has two downloads. Pick one:

- **`Macronaut.exe`**: the portable app, one file of about 17 MB. Put it anywhere you like and double-click it. Nothing else to install.
- **`Macronaut-Setup-2.5.0.exe`**: an installer. It installs for your Windows user only (no administrator prompt), adds a Start menu entry and an uninstaller, and updates an installed Macronaut 2.3 in place.

Windows may show **"Windows protected your PC"**. Click **More info**, then **Run anyway**. Windows does this for any new, unsigned app. See [Troubleshooting](troubleshooting.md#windows-protected-your-pc) if you want the details.

To remove Macronaut, close it and delete the file, or use **Uninstall Macronaut** if you used the installer. Your scripts and settings stay in a folder called `.macronaut` in your user folder (see [Library and scripts](library-and-scripts.md#where-scripts-are-saved)).

Coming from 2.3? On the first start, 2.5 converts your scripts to the new format and keeps the originals in `%USERPROFILE%\.macronaut\scripts-2.x-originals`.

## Your first click (the auto-clicker)

Click **Auto-clicker** at the foot of the step list on the left. A panel slides up.

1. Under **Click interval**, set how long to wait between clicks (hours, minutes, seconds, milliseconds).
2. Under **Click**, pick **Left** or **Right** for the button.
3. Choose **At the cursor** (clicks wherever your pointer is) or **Pick a spot**.
4. Choose **Until stopped**, or a number of times.
5. Move your pointer to where you want it to click, and press **Start**, or press **F8**.
6. Press **Stop**, or **F8** again, to end it. **Esc** stops anything too.

More in [The auto-clicker](basic-mode.md).

## Try a ready-made script

Macronaut arrives with example scripts in its library. Press **Library** at the bottom of the window, double-click one (for example **Auto-clicker** or **Idle movement**) and press **Play**. Each one has a note on the canvas saying what it does and which step to change.

On the very first start, Macronaut also offers to run **Star Macronaut**, an example that shows a script reading the screen and acting on it.

## Record yourself

Press **Record** (top right) and do the task once. Press **F8** or **Esc** to stop. The steps land on the canvas, where you can fix them one by one. See [Recording](recording.md).

## Where next

- Want it to find a button wherever it is? [Detect](detect.md).
- Want a key to start it? [Hotkeys](hotkeys.md).
- A game ignores it? [Input modes](input-modes.md).
