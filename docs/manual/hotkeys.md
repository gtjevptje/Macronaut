# Hotkeys

Back to the [manual home](README.md).

Hotkeys work while another window is in front, so you can start and stop Macronaut without switching to it. All of them are set in **Settings & Stats** (the gear in the title bar), section **Hotkeys**.

## The defaults

| Key | What it does |
|---|---|
| **F8** | Starts and stops. With the auto-clicker panel open it starts the auto-clicker; otherwise it plays the script on the canvas. Pressing it again stops. |
| **Esc** | The panic key. It always aborts a run. |

F8 is also the key that ends a recording, together with Esc. See [Recording](recording.md).

## Change the start/stop key

1. Open **Settings & Stats**, section **Hotkeys**.
2. Under **Hotkeys**, next to **Start / Stop**, press **Capture…**.
3. Press the key or combination you want (for example Ctrl+Shift+A), then **OK**. **Esc** cancels the capture.
4. Press **Apply hotkeys**.

**Extra trigger key** is an optional second key that also starts and stops. Leave it blank to use only the main one.

## Launcher keys: one key per script

You can give a saved script its own key. Pressing it runs that script wherever you are; pressing it again stops it. Pressing a different launcher key switches to that script: only one script runs at a time, because two would share one mouse and one keyboard.

1. Save the script first (see [Library and scripts](library-and-scripts.md)).
2. In **Settings & Stats**, **Hotkeys**, under **Script launcher keys**, press **Add binding**.
3. Press **Capture…** and press the key, then choose the script in the drop-down (**— none —** means no script).
4. Press **Apply launcher keys**. A message lists the bindings.

Rules Macronaut enforces (it tells you what it refused):

- A key already used as Start/Stop, the extra trigger or the panic key cannot be bound.
- The same key cannot be bound twice.
- A single character key (like `a`) is refused, because it would fire every time you typed it. Use a function key, or add a modifier.

A **✕** on a row removes the binding. If you delete a script from the library, its binding is cleared. If a bound script file goes missing, the row shows it as missing.

## Best keys to use

**F13 to F24** are the safest: no application uses them, so they can never clash with something you meant to type. If your keyboard does not have them, a combination like Ctrl+Alt+1 works.

## Macro keys (G1, G2 and so on)

Gaming keyboards often have extra macro keys. Many of them send an ordinary key such as `1`, which Windows cannot tell from the real one. Macronaut cannot tell them apart either. In your keyboard's own software, remap each macro key to something unique like **F13** to **F24**, then bind that here.

## Panic key and failsafe

In **Settings & Stats**, section **Safety**, under **Failsafe**:

- **Enable panic hotkey (always aborts)**, with **Panic key** (default **Esc**). Press **Apply failsafe**.
- **Abort if an unexpected window appears** stops a script when the wrong window comes to the front. Choose **Guard mode**: **Abort if title matches (deny-list)** or **Abort if title does NOT match (allow-list)**, and list **Window titles** separated by commas (for example `Notepad, Chrome`).

## Things to know

- Hotkeys are watched all the time Macronaut is running, including when it is minimised.
- If a hotkey does nothing in a game, the game may be running as administrator, in which case Windows can hide your keys from Macronaut. See [Troubleshooting](troubleshooting.md#my-hotkey-does-nothing).
- The hotkey also reaches the program in front (it is not swallowed), so choose a key that program does not use.
