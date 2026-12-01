# Basic mode

Back to the [manual home](README.md).

Basic is a plain auto clicker. Nothing here needs nodes or wires. Everything below is what you see on the face.

## Click interval

Four boxes: **h**, **m**, **s**, **ms** (hours, minutes, seconds, milliseconds). The click happens once per interval.

- **Max speed**: click as fast as this computer can. The interval boxes switch off while it is ticked.
- If every box is 0 and Max speed is off, Macronaut treats it as Max speed.

## Click

- **Button**: **Left** or **Right**. (Other buttons are available in [Advanced](advanced-node-builder.md#click).)
- **Where**: **At the cursor** clicks wherever your pointer is. **Pick a spot** lets you click a point on screen; the **X** and **Y** boxes fill in. You can also type them.
- **Repeat**: **Until stopped**, or a set number of **times**.

## Options

- **Human mode**: jitters the cursor so the movement is not machine-perfect.
- **Stop after**: stop after this many seconds. **Never** (0) means no timer.

## Start and Stop

- **Start** (green) begins. **Stop** (red) ends it. The small chip next to them shows the start/stop key, **F8** by default.
- While it runs, the boxes are locked.

## Script row

- The **Script** drop-down lists your saved scripts. **— no script —** is the plain clicker you just configured.
- **●** records a new script. **▶** plays the selected script. See [Recording](recording.md) and [Library and scripts](library-and-scripts.md).
- If the selected script is more than a plain clicker, the boxes above switch off and a note says **Edited on the canvas — open Advanced to change it**.

## Title bar

- **Minimize** and **Quit Macronaut** (the cross).
- **⚙** opens **Settings & Stats**: see [Settings](settings.md).
- **Advanced ›** at the bottom opens the canvas.

## Good to know

- Basic and Advanced are two views of the same document: your Basic clicker is a single **Auto-Click** step you can see in Advanced.
- **Esc** always aborts a run (the panic key, on by default).
