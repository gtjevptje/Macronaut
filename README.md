<h1 align="center">Macronaut: free auto clicker and macro recorder for Windows</h1>

<p align="center"><b>An open-source auto clicker that reacts to the screen.</b><br>
It starts as a plain auto clicker and grows into a full macro recorder and
script builder: record your clicks and keystrokes, or draw a script that reacts
when something appears, clicks it where it actually is, and keeps going when it
doesn't. In any Windows app, without writing code.</p>

<p align="center"><b>English</b> · <a href="docs/README.fr.md">Français</a> · <a href="docs/README.de.md">Deutsch</a> · <a href="docs/README.es.md">Español</a></p>

<p align="center">
  <a href="https://github.com/gtjevptje/Macronaut/releases/latest/download/Macronaut.exe"><img alt="Download Macronaut for Windows" src="docs/button-download.svg" width="320"></a>
  <a href="https://apps.microsoft.com/detail/9NBJNC1GD9L3"><img alt="Get Macronaut from the Microsoft Store" src="docs/button-store.svg" width="320"></a>
</p>

<p align="center"><sub>No installer, no account, no runtime. The Store version installs without a Windows warning. Both update themselves.</sub></p>

<p align="center">
  <a href="https://github.com/gtjevptje/Macronaut/releases/latest"><img alt="latest release" src="https://gtjevptje.github.io/Macronaut/badges/latest.svg?v=2.5.5"></a>
  <a href="https://github.com/gtjevptje/Macronaut/releases/latest"><img alt="release date" src="https://gtjevptje.github.io/Macronaut/badges/released.svg?v=2.5.5"></a>
  <a href="https://github.com/gtjevptje/Macronaut/releases"><img alt="downloads" src="https://gtjevptje.github.io/Macronaut/badges/downloads.svg?v=2.5.5"></a>
  <img alt="written in Rust" src="https://gtjevptje.github.io/Macronaut/badges/rust.svg">
  <a href="https://github.com/gtjevptje/Macronaut/actions/workflows/ci.yml"><img alt="CI" src="https://github.com/gtjevptje/Macronaut/actions/workflows/ci.yml/badge.svg?branch=main"></a>
  <a href="LICENSE"><img alt="licence: GPL-3.0-or-later" src="https://gtjevptje.github.io/Macronaut/badges/licence.svg"></a>
</p>

<p align="center"><sub>Free, and made by one person. If Macronaut is useful to
you, a ⭐ on this repository is what helps other people find it.</sub></p>

<p align="center"><img alt="A Macronaut script running on the canvas, with the run log open beside it" src="docs/hero.png" width="100%"></p>

## What Macronaut is

Macronaut takes repetitive mouse and keyboard work off your hands on Windows, without writing code. At its simplest it is an auto clicker with an interval and a stop hotkey. For longer jobs, you record what you do once and Macronaut turns it into a readable script of steps: edit them, add waits, loops and conditions that react to what is on the screen, and run it again whenever you need it. Scripts are plain JSON files that you own, can read and can back up.

It is made for ordinary users, not programmers: a safe, transparent way to stop doing the same clicks by hand, whether that is data entry, form filling, testing, idle games or other routine work that strains your hands and wrists. Everything runs on your PC, and there is no account.

Version 2.5 is a ground-up rewrite in Rust: the same app you know, a fraction of the size, with a cleaner window and every screen polished.

## The first two minutes

1. **The auto-clicker is one click away.** Open the Auto-clicker panel at the
   bottom left: interval, button, how many times, where. Press Start or F8.
   If that is all you came for, you are finished.
2. **Example scripts are already in the library.** A plain auto-clicker and
   Idle movement, which keeps a game from kicking you for being away.
   Open one and press Play. Nothing to set up first.
3. **The canvas is where scripts live:** boxes for the things it does, wires
   for the order. Record yourself and it lands there as editable steps, or
   draw it yourself.

## What it does that a plain auto clicker cannot

**It reacts to the screen, and clicks where things actually are.**
Point it at a button, a dialog or an icon. It searches the screen until that
appears and clicks it where it found it, not at a coordinate that was right
yesterday. Text works the same way, read with Windows' own OCR, and so does a
single pixel changing colour.

<p align="center"><img alt="The Detect editor: look for an image on the screen, test the match, and click where it was found" src="docs/detect.png" width="100%"></p>

**It decides.** Every detection has a *found* branch and a *not found* branch,
so a script can handle the dialog that never appeared instead of hammering the
spot where it should have been. With loops, variables and jumps to go with it.

**Keyboard and mouse in one script.** Clicks, keystrokes, chords, drags, scroll
flicks and held keys, in whatever order you need them — hold **W** to keep
moving while the mouse clicks, and everything is released when the run ends,
stops or fails.

**It reaches programs that ignore ordinary input.** Selectable input backends,
down to the **Interception** kernel driver. Many games discard injected input;
the lower backends look like a real keyboard to them.

<p align="center"><img alt="The auto-clicker panel open inside the main window: interval, button, where to click, repeat, Start" src="docs/auto-clicker.png" width="100%"></p>

If you have ever thought *"I do this exact thing twenty times a day"*, that
is the thing Macronaut is for.

Coming from another tool? There are honest comparisons — each one saying what
the other still does better, because there is always something:
[**vs AutoHotkey**](https://gtjevptje.github.io/Macronaut/autohotkey-alternative.html) if you have been
meaning to learn it for a year, and
[**vs TinyTask**](https://gtjevptje.github.io/Macronaut/tinytask-alternative.html) if you have re-recorded
the same clicks three times because a window moved.

Just want the clicker? [**The auto clicker page**](https://gtjevptje.github.io/Macronaut/auto-clicker.html)
covers setting one up, choosing an interval, and the two things nobody explains:
why antivirus complains about every tool in this category, and how you stop the
thing once it is running. There is also a
[**click speed test**](https://gtjevptje.github.io/Macronaut/click-speed-test.html) — no ads, no sign-up,
runs in the page.

## Free, all of it

No trial, no watermark, no account, no advertising, and no limit on what a
script can do. Every feature on this page is in the download.

## What it can do

**Just click something, over and over** *(the Auto-clicker panel)*
- Interval in hours / minutes / seconds / milliseconds, or **Max speed**
- Left or right button, at the cursor or at a spot you pick off the screen
- Repeat a set number of times or until you stop it, with a stop-after timer
- Human mode jitters the cursor so the movement is not machine-perfect
- Start and Stop, plus a global hotkey (F8)

**Build a script visually**
- **Click**, **Auto-click**, **Move**, **Drag**, **Scroll**, **Type**, **Key**,
  **Wait**, **Detect**, **If / Else**, **Loop**, **Set Var**, **Go to**, **End**
  and **Comment** boxes
- Wire them together and press Play — the running step lights up as it goes,
  and the run log says what each step did
- Group a region with a comment box; drag the box and everything on it moves
- Copy, paste and duplicate across the whole script or a selection

**React to what's on screen**
- **Find an image** — click a button, a dialog or an icon as soon as it appears
- **Read text** — react when specific words show up, using Windows' built-in OCR
- **Check a pixel** — the cheapest possible "is the panel open yet?"
- Every detection has a **✓ true** and a **✗ false** branch

**Record instead of build**
- Hit Record and work normally — clicks, keystrokes, chords, scroll flicks and
  drags land on the canvas as editable steps, pauses as Wait steps
- Clicks on Macronaut's own window are left out

**Run it your way**
- Global start/stop hotkey that works while another window is focused
- Bind **different scripts to different keys** — one keypress launches one script
- Playback speed, loop counts, per-step delays

**Small and quiet**
- One 17 MB `.exe` (or a 7 MB installer), no runtime, no admin needed to run
- Checks for updates and applies them on restart, verified by SHA-256
- Three themes, Graphite, Ember and Legacy Macronaut, each in a deep and a soft cut
- Always-on-top mode and a tray icon

## Guides

One job, start to finish, with the exact steps in Macronaut:

| For games | For everyday work |
|---|---|
| [An auto clicker for idle games](docs/guides/idle-game-auto-clicker.md) | [A free macro recorder for Windows 10 and 11](docs/guides/macro-recorder.md) |
| [An auto clicker for Minecraft: AFK fishing, farms and held clicks](docs/guides/minecraft-auto-clicker.md) | [A free auto typer for Windows](docs/guides/auto-typer.md) |
| [Auto key presser](docs/guides/auto-key-presser.md) | [A free mouse jiggler for Windows](docs/guides/mouse-jiggler.md) |
| [Auto clicker with image recognition](docs/guides/image-recognition-auto-clicker.md) | [A Pulover's Macro Creator alternative that is still updated](docs/guides/pulovers-macro-creator-alternative.md) |
| [OP Auto Clicker alternative](docs/guides/op-auto-clicker-alternative.md) | |

Everything else, screen by screen, is in the **[user manual](docs/manual/README.md)**.

## Questions people ask

### I just want an auto-clicker. Do I have to learn the node thing?

No. Open the Auto-clicker panel at the bottom left of the window: set the interval, pick a button, choose how many times, press Start. No nodes, no wires. The canvas is there when you want more.

### Is it really free?

Yes, all of it. There is no trial, no watermark, no account, no advertising and no limit on what a script can do. Nothing expires and nothing nags you.

### Why Rust?

Because a tool that sends keystrokes for you should be small, fast and easy to check. The 2.3 line was Python bundled into a 78 MB file; 2.5 is the same app rewritten from the ground up in Rust, in one 17 MB file with nothing to unpack. Your scripts and settings carry over: they are converted once, the first time 2.5 starts, and the originals are kept in a backup folder.

### How is this different from AutoHotkey?

AutoHotkey is a scripting language, and a good one — if you are willing to learn it. Macronaut is the same idea without the code: you record what you do, or drag steps onto a canvas and wire them together. AutoHotkey will do things Macronaut cannot; Macronaut you can use this afternoon. There is [a side-by-side comparison](https://gtjevptje.github.io/Macronaut/autohotkey-alternative.html), including what AutoHotkey still does better.

### Will it work in a game?

Often, yes — but read the warning further down this page first, because many online games ban automation and can ban your account for it. Technically: some games ignore ordinary injected input, so Macronaut has several input backends, the lowest of which is a kernel driver that looks like a real keyboard.

### Does it work in Roblox?

Yes. The Auto-clicker panel does the clicking in simulators, the Idle movement
script keeps Roblox from kicking you for being away, and a Detect step clicks a
button only once it is on the screen. Roblox's terms forbid third-party tools
that give you an unfair advantage, and many experiences ban auto clickers, so
read the rules of the game you play before you leave it running.

### Does it need an internet connection?

Only to check for updates, which you can turn off. Scripts run entirely on your machine.

### Is Macronaut open source?

Yes, all of it, under the GNU GPL v3. Every line that goes into the download is in this repository: the input backends, the update checker, the lot. You can read it, change it, and share what you change.

## Privacy

There are no accounts. Scripts run entirely on your machine, and nothing you
record, type or see is ever sent. The update check and an anonymous count of
how many copies are in use, with nothing about you or your scripts, can each be
turned off in Settings. Crash reports go only if you agree, and
feedback only when you send it. A crash report carries the error, the version and which step was running, never
your scripts, your keystrokes or anything on screen.

The [full privacy policy](https://gtjevptje.github.io/Macronaut/privacy.html) says exactly what is sent
and how to have it deleted.

## Requirements

Windows 10 or 11, 64-bit. Nothing else — everything is inside the `.exe`.

## A word of warning

Macronaut sends real keyboard and mouse input. **Many online games and services
forbid automation in their terms of service, and using it against them can cost
you your account.** That is your call to make — read their rules first. There is
no warranty of any kind; see sections 15 and 16 of the
[licence](https://github.com/gtjevptje/Macronaut/blob/main/LICENSE).

## Build it from source

Everything that goes into the released `.exe` is in this repository. You need
Windows 10 or 11 and Rust 1.95 or newer.

```powershell
git clone https://github.com/gtjevptje/Macronaut
cd Macronaut/crates
cargo run --release -p macronaut      # build and run it
cargo test --workspace                # the test suite
```

The code is a Cargo workspace of small crates, each with one job; every push
runs formatting, Clippy, the tests and a licence and security audit of the
dependencies. Issues and pull requests are welcome. It is a one-person project,
so replies are not instant. [CONTRIBUTING.md](.github/CONTRIBUTING.md) covers the layout
and the code standard; security bugs go to email rather than the issue tracker,
see [SECURITY.md](.github/SECURITY.md).

## Licence

**Free software, under the GNU General Public License v3.0 or later.**
Copyright © 2026 gtjevptje. `SPDX-License-Identifier: GPL-3.0-or-later`

Run it, read it, change it, pass it on. The one obligation is that a modified
version you distribute — as source or as a built `.exe` — comes with its changes
published under the same licence. Releases from 2.3.3 onward are GPL; builds
published before 30 August 2026 remain under the EULA they shipped with.

The licence and the third-party notices also ship inside the app, under
**Settings › About**.

## More

Guides, comparisons and a click speed test live on the
**[Macronaut website](https://gtjevptje.github.io/Macronaut/)**.

## Getting in touch

**[macronaut.app@gmail.com](mailto:macronaut.app@gmail.com)** — bug reports. It is one person, not a ticket queue.

---

<p align="center">
  <a href="https://github.com/gtjevptje/Macronaut/releases/latest/download/Macronaut.exe"><img alt="Download Macronaut for Windows" src="docs/button-download.svg" width="280"></a>
  <a href="https://apps.microsoft.com/detail/9NBJNC1GD9L3"><img alt="Get Macronaut from the Microsoft Store" src="docs/button-store.svg" width="280"></a>
</p>
