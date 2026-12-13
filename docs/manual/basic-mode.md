# The auto-clicker

Back to the [manual home](README.md).

The auto-clicker is a plain auto clicker. Nothing here needs nodes or wires.

Open it with the **Auto-clicker** button at the foot of the step list on the left of the window. A panel slides up over the list; the cross in its header (or **Esc**) closes it again. While it clicks, the button turns green and counts the clicks, so you can close the panel and still see it working.

![The auto-clicker panel open beside the canvas](../auto-clicker.png)

## Click interval

Four boxes: **h**, **m**, **s**, **ms** (hours, minutes, seconds, milliseconds). The click happens once per interval.

- **Max speed**: click as fast as this computer can. The interval boxes switch off while it is ticked.
- If every box is 0 and Max speed is off, Macronaut treats it as Max speed.

## Click

- **Button**: **Left** or **Right**. (Other buttons are available on the canvas, see [the node builder](advanced-node-builder.md#click).)
- **Where**: **At the cursor** clicks wherever your pointer is. **Pick a spot** lets you click a point on screen; the **X** and **Y** boxes fill in. You can also type them.
- **Repeat**: **Until stopped**, or a set number of **times**.

## Options

- **Human mode** (on by default): jitters the cursor so the movement is not machine-perfect.
- **Stop after**: stop after this many seconds. **Never** (0) means no timer.

## Start and Stop

- A line above the buttons says what **Start** will do, for example "10 clicks a second, until stopped".
- **Start** begins. **Stop** (red) ends it. The small chip on the button shows the start/stop key, **F8** by default.
- While it runs, the boxes are locked.

## F8: auto-clicker or script?

**F8** starts the auto-clicker while its panel is open. With the panel closed, F8 plays the script on the canvas instead. Pressing it again stops whatever runs.

## Shrink to the auto-clicker

The button beside the panel's close button shrinks the whole window down to the auto-clicker panel; press it again (**Show the editor**) to get the full window back at its old size. While shrunk, **F8** starts and stops the auto-clicker, and you can drag the panel by its header.

## It never clicks on Macronaut

If the click point is over one of Macronaut's own windows, that click is skipped (and not counted) and the line above **Start** says **Paused over Macronaut** until the point moves off it.

## Good to know

- The auto-clicker is separate from the script on the canvas: changing one never changes the other.
- To save a clicker as a script, or give it its own launcher key, use the **Auto-clicker** example in the library: it is the same clicker as one **Auto-Click** step (see [the node builder](advanced-node-builder.md#auto-click)).
- **Esc** always aborts a run (the panic key, on by default).
