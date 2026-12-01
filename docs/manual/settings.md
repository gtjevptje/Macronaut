# Settings

Back to the [manual home](README.md).

Open **Settings & Stats** with the **⚙** button in the title bar (on either face). It slides over the window. The **Settings** tab holds everything below, in this order. **‹ Back** or **✕** closes it. Changes are saved automatically.

## Hotkeys

**Start / Stop** (default **F8**) and an optional **Extra trigger key**. Press **Capture…** and then the key you want; finish with **Apply hotkeys**. Details in [Hotkeys](hotkeys.md).

## Script launcher keys

Give a saved script its own key (**＋ Add binding**, then **Apply launcher keys**). See [Hotkeys](hotkeys.md#launcher-keys-one-key-per-script).

## Failsafe · safety

- **Enable panic hotkey (always aborts)** and **Panic key** (default **Esc**).
- **Abort if an unexpected window appears**, with **Guard mode** (**Abort if title matches (deny-list)** or **Abort if title does NOT match (allow-list)**) and **Window titles** (comma-separated).
- **Apply failsafe** activates them.

## Click region · advanced

**Keep clicks inside a region**: every click is kept inside a rectangle on screen, even when it follows the cursor. Useful so a script cannot click outside a game window. Set **Top-left** and **Size**, or use **Select region on screen…** to drag a box.

## Auto-pause on focus loss

**Pause when the target window isn't focused**: clicking pauses whenever the window you named is not in front. Fill in **Window title contains** (for example `Notepad`).

## Key blacklist · advanced

A safety net: any key listed here is never sent by scripts, for example `win` or `f4`. Type a key name under **key name, e.g. f4 or win**, then **Add**. Select one and press **Remove** to unblock it.

## Pointer movement

- **Move the cursor to the target instead of jumping**: on by default. The cursor glides to the click point like a hand would. Some programs need this to see hover effects and open menus. Turn it off for the fastest possible clicking on targets that do not care.
- **Travel speed**: how fast the cursor glides, in pixels per second. A glide is never instant and never takes more than a few seconds.
- **Human mode** (on the Basic face) also bows the path slightly and adds a tiny tremor.

## Typing defaults

- **Typing speed** (default 10 chars/s): used by **Type text** steps that do not set their own.
- **Gap between keys** (default 50 ms).
- **Input backend**: **Standard (pynput)**, **SendInput scancodes — raw-input games**, **Interception driver — games that block injection**. See [Input modes](input-modes.md).
- **Key hold time** (default 60 ms): how long a tapped key stays pressed.
- **Typing layout**: **This keyboard's layout**, or **QWERTY (US)** for games that read every key through a US table. Affects **Type text** on SendInput and Interception.

## Appearance

- **Theme**: **Cosmic** (default), **Mission Control** (a navy console), **Graphite** (a tight dark look), **Daylight** (a clean light theme). The whole app restyles instantly.
- **Keep Macronaut above other windows**: useful while automating something fullscreen, so you can still see whether a script is running.

## Updates

- **This version** shows the version you run (2.3.7) and **Check now**.
- **Check for updates automatically** (on by default): one small request to GitHub at start-up. Untick it and Macronaut never contacts the network on its own.
- **Download updates in the background** (on by default).
- When an update is ready the button **Install and restart** appears. Updates are verified before anything is replaced.
- A start-up window may say **Macronaut (version) is available**, with **Skip this version**, **Later**, **Install and restart**.

If you run from source, updates only report what is available.

## Crash reports

**Send a report when Macronaut crashes**: off until you say yes. **View pending reports** shows exactly what would be sent. See [Privacy](privacy.md).

## About & legal

The version and copyright line, **Licence** (the GNU GPL), **Third-party notices**, **Source code** (opens GitHub), **★ Star on GitHub** and **Report a problem**.

## Stats tab

The second tab, **Stats**, shows **This session** (clicks per second, keys per second, elapsed time, total clicks, total keys) and a **History** of past sessions with **Export CSV…** and **Clear history**.
