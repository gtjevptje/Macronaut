# Library and scripts

Back to the [manual home](README.md).

A **script** is what you build on the canvas or record: a set of steps and wires. Macronaut keeps your scripts in a library you can browse, open and merge.

## Ready-made scripts

A brand-new library comes with three example scripts that need nothing filled in. Press **Play** and something happens. Each one has a note on the canvas saying what it does, how to stop it and which node to double-click.

| Script | What it does |
|---|---|
| **Auto-clicker** | Ten clicks a second, wherever the pointer is. Double-click its step for another speed, a fixed spot or a finish line. |
| **Idle movement** | Keeps a game from kicking you for being away: every half minute it steps forward and back (W, then S). |
| **Star Macronaut** | A tour of what a script can do: it opens Macronaut's GitHub page, finds its way by reading the screen and stars it. Every step checks the screen first. |

The examples are written once, into an empty library. If you already had scripts, or deleted an example, press **Add examples** in the library to put back any you do not have. It never overwrites a script with the same name.

## The library

Open it with **Library** at the bottom of the window.

- Double-click a script to open it. Opening replaces what is on the canvas.
- **Search…** filters the list, and the list sorts by name or by most recently changed. Ctrl-click to select several.
- **Open**: load the selected script into the builder.
- **Merge**: join the selected scripts end to end into one new script.
- **Import…**: copy a `.json` script from anywhere into your library.
- **Export…**: save a copy of the selected script somewhere else.
- **Open folder**: show the library in Explorer.
- **Add examples**: see above.
- **Delete**: moves the selected scripts to a `_deleted` folder; it does not erase them. If a script had a launcher key, the key binding is cleared. The Delete key does the same. Right-click a script for **Open**, **Rename**, **Duplicate**, **Export…**, **Merge selected** and **Delete**.
- Scripts with a launcher key are marked in the list. See [Hotkeys](hotkeys.md#launcher-keys-one-key-per-script).

## Saving

Press **Save** at the bottom of the window. The script is saved into your library as a `.json` file, under the name shown in the title bar; click that name to rename the script. If the save fails, your script stays open and the old file on disk is not changed.

**Clear** removes all nodes (it asks first).

If Macronaut is closed with a script that was never saved, it offers to open it again at the next start.

## Where scripts are saved

In a folder named `.macronaut` in your Windows user folder:

- Scripts: `%USERPROFILE%\.macronaut\scripts`
- Deleted scripts: `%USERPROFILE%\.macronaut\_deleted`
- Settings: in `%USERPROFILE%\.macronaut` too.
- Scripts from Macronaut 2.x: on the first start of 2.5 they are converted to the new format, and the originals are kept in `%USERPROFILE%\.macronaut\scripts-2.x-originals`.

**Open folder** in the library takes you straight to the scripts folder.

## The JSON file

A script is plain text in JSON. You can read it, copy it to another computer, back it up, or send it to someone: they use **Import…**. It contains a list of nodes (each with a type, its settings and its position on the canvas) and a list of wires between them. It does not contain anything about you.

Which key launches which script is a property of your keyboard, not of the script, so launcher keys are stored in your settings and a shared script never carries them.

Edit scripts by hand only if you are comfortable with JSON; use the app for anything else. Keep a copy first.

## Tips

- Name scripts by what they do ("Collect daily reward"), not how they work.
- Image-based scripts keep a path to the picture. If you move the picture file, the Detect node cannot find it. Keep the pictures in a fixed folder.
