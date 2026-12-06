# Input modes

Back to the [manual home](README.md).

Macronaut can send your clicks and key presses in three ways. Pick one in **Settings & Stats**, section **Typing**, in the **Input backend** drop-down. It applies to clicks, keys and typing alike.

| Option in the list | Use it for |
|---|---|
| **Standard** | Ordinary Windows programs: browsers, office apps, most launchers. This is the default. |
| **SendInput scancodes — raw-input games** | Games and programs that read keys by their physical position, not as letters. Try this first when the default does nothing in a game. |
| **Interception driver — games that block injection** | Programs that reject every kind of software-sent input. It needs a separate driver. |

## Which one should I use?

1. Start with **Standard**. If it works, stop there. It is the fastest and needs nothing extra.
2. If the program ignores it (typically a game), switch to **SendInput scancodes** and try again.
3. If it still ignores it, **Interception** is the last resort. It acts like a real keyboard and mouse, but it needs a driver installed and a restart.

Switching costs nothing; your scripts do not change.

## Standard

Sends keys the usual way. Fine for normal windows, ignored by many games.

## SendInput scancodes

Sends hardware key positions ("the key in the W spot") instead of characters. Games on raw input or DirectInput accept these. It has one thing to know about: because a key position is not a letter, the program receiving it decides which letter it becomes. If you type `a` and a game shows `q`, that game reads every key through a US table: in **Settings & Stats**, **Typing**, **Typing layout**, switch to **QWERTY (US)**. (If your keyboard is already QWERTY there is nothing to choose.)

## Interception driver

Interception is a separate Windows driver that injects input at a level below normal programs. Some games that reject everything else accept it.

- It is not part of Macronaut. You install it yourself: a one-time install of the driver in an administrator terminal, then a restart.
- Until it is installed, the list shows it as **Interception driver — games that block injection  (driver not installed)**, and a run uses **SendInput scancodes** instead (the run log says so).
- Interception talks to the mouse and the keyboard as separate devices and has to be told once which of your devices are the real ones. If input silently goes nowhere, that step is probably missing: ask on the [GitHub issues page](https://github.com/gtjevptje/Macronaut/issues).
- If the game runs as administrator, Macronaut may need to run as administrator too to hear your hotkeys (not to send input).

## Related settings

- **Key hold time** (Settings, **Typing**, default 60 ms): how long a tapped key stays down. Games read input once per frame and miss instant taps; 40 to 100 ms is reliable.
- **Send as** on a **Type text** node: **Automatic**, **Characters**, **Key presses**. Automatic follows the backend: characters on Standard, key presses on SendInput and Interception.
- **Move the cursor to the target instead of jumping** (Settings, **Mouse**, **Pointer movement**): a smooth glide is read as real movement by programs that sample the cursor once a frame. Leave it on for games.

## A reminder

Many online games forbid automation. Using any of this against their rules can get your account banned. Read the rules first.
