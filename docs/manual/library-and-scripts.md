# Library and scripts

Back to the [manual home](README.md).

A **script** is what you build on the canvas or record: a set of steps and wires. Macronaut keeps your scripts in a library you can browse, open and merge.

## Ready-made scripts

A brand-new library comes with example scripts that need nothing filled in. Press **Play** and something happens. Each one has a note on the canvas saying what it does, how to stop it and which node to double-click.

| Script | What it does |
|---|---|
| **Auto-clicker** | Ten clicks a second, wherever the pointer is. |
| **Click 100 times then stop** | The same clicker with a finish line. Change **After a number of clicks** to pick another number. |
| **Click once every 30 seconds** | Slow enough to keep a screen or session from going idle. |
| **Type a block of text** | Waits three seconds so you can click into a text box, then types a block of text. Double-click the Type node to put your own text in. |
| **Press a key 50 times** | Waits three seconds, then presses Down 50 times. Change the key and the count in the key node. |
| **Example - react to the screen** | Looks for the word "Done" for two minutes and stops when it sees it. It only looks; it clicks nothing. A small demo of Detect and Loop. |

The examples are written once, into an empty library. If you already had scripts, or deleted an example, press **Add examples** in the library to put back any you do not have. It never overwrites a script with the same name.

## The library

Open it with **Library** in the Advanced footer.

- Double-click a script to open it. Opening replaces what is on the canvas.
- **Search…** filters the list. Ctrl-click or Shift-click to select several.
- **Open**: load the selected script into the builder.
- **Merge**: join the selected scripts end to end into one new script.
- **Import…**: copy a `.json` script from anywhere into your library.
- **Open folder**: show the library in Explorer.
- **Add examples**: see above.
- **Delete**: moves the selected scripts to a `_deleted` folder; it does not erase them. If a script had a launcher key, the key binding is cleared. You can also press the Delete key or right-click for **Open**, **Merge selected**, **Delete**.
- Scripts with a launcher key are marked in the list. See [Hotkeys](hotkeys.md#launcher-keys-one-key-per-script).

## Saving

In Advanced, press **Save**. A save dialog (**Save Script**) opens in your library folder. Pick a name; the script is saved as a `.json` file. If the save fails, your script stays open and the old file on disk is not changed.

**Clear** removes all nodes (it asks first).

If Macronaut is closed with a script that was never saved, it offers to open it again at the next start.

## Where scripts are saved

In a folder named `.macronaut` in your Windows user folder:

- Scripts: `%USERPROFILE%\.macronaut\scripts`
- Deleted scripts: `%USERPROFILE%\.macronaut\_deleted`
- Settings: in `%USERPROFILE%\.macronaut` too.

**Open folder** in the library takes you straight to the scripts folder.

## The JSON file

A script is plain text in JSON. You can read it, copy it to another computer, back it up, or send it to someone: they use **Import…**. It contains a list of nodes (each with a type, its settings and its position on the canvas) and a list of wires between them. It does not contain anything about you.

Which key launches which script is a property of your keyboard, not of the script, so launcher keys are stored in your settings and a shared script never carries them.

Edit scripts by hand only if you are comfortable with JSON; use the app for anything else. Keep a copy first.

## Tips

- Name scripts by what they do ("Collect daily reward"), not how they work.
- Image-based scripts keep a path to the picture. If you move the picture file, the Detect node cannot find it. Keep the pictures in a fixed folder.
