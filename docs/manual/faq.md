# FAQ

Back to the [manual home](README.md).

## Do I have to learn the node thing to use it?

No. Click **Auto-clicker** at the foot of the step list for a plain auto clicker: set the interval, pick a button, choose how many times, press **Start**. The canvas is there if you ever want it. See [The auto-clicker](basic-mode.md).

## Is it really free?

Yes, all of it. No trial, no watermark, no account, no advertising, and no limit on what a script can do.

## What does "reacts to the screen" mean?

A normal auto clicker clicks a fixed spot. Macronaut can look for a button, some words or a colour, and click where that thing actually is, or take a different path when it never shows up. See [Detect](detect.md).

## Is it safe? Windows says it is not.

Windows warns about any new unsigned program. Click **More info**, then **Run anyway**. See [Troubleshooting](troubleshooting.md#windows-protected-your-pc). The source is public under the GPL, so anyone can read exactly what it does.

## Does it work in games?

Often, yes, but many online games ban automation and can ban your account for it. Technically, some games ignore ordinary input, so Macronaut has three input modes. See [Input modes](input-modes.md).

## Does it need the internet?

Only to check for updates and for the anonymous usage count, and you can turn both off. Scripts run entirely on your computer. There is no account to sign in to.

## Does it use my screen or keystrokes for anything?

Image and text matching happens on your computer; nothing is uploaded. See [Privacy](privacy.md).

## Where is my stuff saved?

In `%USERPROFILE%\.macronaut`: scripts in `scripts`, deleted scripts in `_deleted`, and the 2.x originals of converted scripts in `scripts-2.x-originals`. See [Library and scripts](library-and-scripts.md).

## How do I stop it?

**Esc** always aborts. **F8** toggles start and stop. **Stop** in the auto-clicker, or the **Stop** that replaces **Play** while a script runs. See [Hotkeys](hotkeys.md).

## Can I give each script its own key?

Yes: **Script launcher keys** in Settings. See [Hotkeys](hotkeys.md#launcher-keys-one-key-per-script).

## Can it hold a key down while it clicks?

Yes. Use a **Type** node with **Action: Hold down — keep it pressed**, add your click nodes, then a **Type** node with **Release — take keys back up**. Held keys are always released when the run ends or you press Stop. See [the node builder](advanced-node-builder.md#type).

## Can it scroll, drag or press a mouse side button?

Yes: **Click** nodes have **Click**, **Move**, **Drag** and **Scroll**; buttons include **Back** and **Forward**.

## Can it type text?

Yes: **Type**, then **Type text**. Set the speed, and **Send as** if a game does not take it.

## Can it click only when a window is in front?

Yes: **Auto-pause on focus loss** in Settings, or **Only click while…** on an Auto-Click node.

## How do I make a script run again and again?

Use a **Loop** node (**Repeat N times**, **While condition true**, **Until condition true** or **Forever**). In the auto-clicker, **Until stopped**.

## What does closing the window do?

The cross (**Quit Macronaut**) quits the program. **Minimize** puts it on the taskbar. A tray icon offers **Start**, **Stop**, **Show Window** and **Quit** while it runs.

## Can I use it on several computers?

Yes. There is nothing to activate and nothing counts machines.

## Does it work on Mac or Linux?

No. Windows 10 and 11, 64-bit only.

## How do I update?

It checks by itself (turn it off in Settings) and installs when you press **Install and restart**. See [Settings](settings.md#updates).

## How do I report a bug?

The **Feedback** button in the title bar (or **Report a problem** in **Settings**, **About**) opens a short feedback box; or use the issues page on GitHub. It is a one-person project, so replies are not instant.

## What licence is it under?

GPL-3.0-or-later. Settings, **About** has the licence text and third-party notices.
