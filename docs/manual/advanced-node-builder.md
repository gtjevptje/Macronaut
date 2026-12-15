# The node builder

Back to the [manual home](README.md).

Macronaut's window is a canvas. Each **node** is one thing the script does. **Wires** between them set the order. Press **Play** and the running node lights up.

## The screen

- **Left: ADD NODE** buttons: **Click**, **Type**, **Wait**, **Detect**, **If / Else**, **Loop**, **Set Var**, **Go to**, **End**, **Comment**. Under them, the **Auto-clicker** button opens [the auto-clicker](basic-mode.md).
- **Centre: the canvas.** A green **Start** node is already there.
- **Top right: Record** and **Play** (see [Recording](recording.md)). While a script runs, Play becomes **Stop**.
- **Right edge: RUN LOG** tab. It opens a log of the last run, with **Copy** and **Clear**.
- **Footer:** **Speed** (0.5×, 1×, 2×, 5× or any value from 0.1× to 50×), then **Fit**, **Node settings**, **Library**, **Save**, **Clear**.

## Building a script

1. Click a button in **ADD NODE**, or drag one onto the canvas. A new node attaches itself to the end of the chain.
2. **Double-click** a node to edit it.
3. **Drag a port** (the small dot on the node's edge) onto another node to wire them. Right-drag a node onto another to wire it as well; do it again to unwire.
4. **Drop a wire on empty space** to pick the next step from a menu: it lands there, already wired. In that menu, type a step's letter to pick it (**C** Click, **T** Type, **W** Wait, **D** Detect, **I** If / Else, **L** Loop, **S** Set Var, **G** Go to, **E** End); **Esc** closes it with nothing added. **Ctrl+Shift** plus the same letter adds that step after the selected one, without the menu.
5. Press **Play**.

Canvas controls:

- Drag empty space to pan. Scroll to zoom. **Fit** shows the whole script.
- **Ctrl+drag** selects a region.
- **Delete** removes the selection. Drag a node to the bin that appears to delete it.
- **Ctrl+C**, **Ctrl+X**, **Ctrl+V**, **Ctrl+D** (duplicate), **Ctrl+A**.
- **Ctrl+Z** undoes the last change to the script, **Ctrl+Y** (or **Ctrl+Shift+Z**) redoes it; a whole drag is one step. **Ctrl+S** saves the script.
- Right-click empty space for **Add node**, **Comment box**, **Paste**, **Fit to view**.
- Double-click a wire to add a bend (a *reroute point*) so long return wires stay readable. Right-click a wire for **Delete connection**.

Right-click a node for:

- **Edit…**, **Name…** (a name lets **Go to** and error recovery jump to it), **Colour**.
- **Duplicate**, **Copy**, **Paste**.
- **Delay before…**: pause before this node runs, in milliseconds.
- **Error handling…** (action nodes): see [Error handling](#error-handling).
- **Delete node**.

## The nodes

### Start

Where every run begins. It cannot be deleted. Wire it to your first node.

### Click

**Click** is really four steps behind one button. At the top of the editor, switch between **Click**, **Move**, **Drag** and **Scroll**.

**Click**

- **Position** X and Y, in desktop pixels (a second monitor works the same). **Pick position**: click the spot on screen and X and Y fill in.
- **Button**: **Left**, **Right**, **Middle**, **Back**, **Forward** (the two side buttons, Mouse 4 and Mouse 5).
- **Press**: **Single**, **Double** or **Hold**. With **Hold**, **Hold for** sets how long the button stays down.
- **Holding**: tick **Ctrl**, **Alt**, **Shift**, **Win** to hold those keys during the click (Ctrl-click, Shift-click).
- **Delay before**: pause before this click.

**Move** puts the pointer somewhere without clicking (to open a menu that opens on hover, for example). **Position**, **Delay before**.

**Drag** presses at one point, moves, and lets go at another.

- **From** and **To** positions, each with **Pick position**.
- **Button**, **Travel time** (how long the pointer takes to get there; default 400 ms) and **Holding**.
- The pointer moves in small steps along the way, so the target sees a swipe and not a jump.

**Scroll** turns the mouse wheel.

- **Point at**: **Where the cursor is**, or **At a position**.
- **Direction**: **↑ Up**, **↓ Down**, **← Left**, **→ Right**.
- **Notches**: how many wheel clicks (1 to 999, default 3).
- **Speed**: notches per second, or **as fast as possible**.
- **Holding**: Ctrl, Alt, Shift, Win.

### Type

Switch between **Key / combo** and **Type text**.

**Key / combo**

- **Keys**: press **Click here, then press a key…**, then press one key or several together (W+A, Ctrl+C). Capture ends when you let go. **Esc** cancels.
- **Action**:
  - **Tap — press and release**: a quick press, held for the **Key hold time** in [Settings](settings.md#typing).
  - **Hold for a set time**: presses, waits **Hold for**, releases. The script waits until it is done.
  - **Hold down — keep it pressed**: presses and moves on, so the next nodes run with the key still down.
  - **Release — take keys back up**: releases the captured keys. Capture nothing and it releases everything held.
- **Repeat**: how many times (for Tap and Hold for a set time).

Anything still held is released automatically when the run ends or you press Stop.

**Type text**

- **Text to type**: any text, several lines allowed.
- **Speed (chars/s)**: **as fast as reliable** is about 33 characters a second. Higher is possible but a game may miss characters.
- **Send as**: **Automatic** (follows the input backend in Settings), **Characters** (sends the letter itself, best for ordinary windows), **Key presses** (sends the key position, which games read). Text vanishing in a game: try **Key presses**. Wrong letters: try **Characters**.

### Wait

**Wait duration (ms)**: pause for that long. The **Speed** setting in the footer scales waits.

### Detect

Looks at the screen. Three kinds: **Image**, **Text**, **Pixel**. All options are in [Detect](detect.md). A Detect node has two outputs: the plain output (it found it) and **⚠ error** (it gave up).

### If / Else

Checks something once, then goes down one of two wires.

- **Check**, **Condition**: **Image on screen**, **Text on screen**, **Pixel colour**, **Window in front**, **Variable**, **Always** or **Never**. Tick **NOT (invert)** to flip the result.
- For image and text checks, **Wait up to** says how long to keep looking before it counts as not found (**instant (0 s)** to 3600 s, default 5).
- Outputs: **✓ true** (the check holds) and **✗ false** (it does not, or it timed out).

### Loop

Repeats the nodes wired to its **↻ body** output. The last body node wires back to the Loop. When it finishes, the script follows **done**.

- **Mode**: **Repeat N times** (with **Repeat count**), **While condition true**, **Until condition true**, **Forever**.
- **Safety cap (max iterations)**: a limit so a loop cannot run forever by accident (default 100000).
- Loop conditions are checked instantly, once per round.

### Set Var

Keeps a number or text under a name. **Variable name**, then an **Operation** (**Set to**, **Add**, **Subtract**, **Multiply by**, **Divide by**) and a **Value**. Use it as `{name}` in a Type or Wait step, or check it in an If / Else or Loop with **Condition: Variable**.

### Go to

Jumps to another node, by name.

1. Give the target node a name: the **Name** field in its editor, or right-click it and choose **Name…**.
2. Double-click **Go to** and pick it under **Go to node**.

### End

Stops the run. Wire any branch to an **End** to finish there.

### Comment

A titled box behind your nodes. Drag the box and everything standing on it moves. Double-click to edit its text; right-click for **Colour**. Select several nodes and press **C**, or click the **Comment** button, to draw a comment around them; with nothing selected the button puts a new box in the middle of the view. Deleting a comment keeps the nodes inside it. A comment does nothing when the script runs.

### Auto-Click

A whole auto clicker in one node. It has no button on the palette; the **Auto-clicker** example in the library uses one, and 2.x scripts made on the old Basic face open as one. Double-click it to change:

- **Click**: **Button** (Left, Right, Middle), **Type** (Single, Double, Hold), **Hold for**.
- **Rate**: **As fast as possible**, or **Every** so many milliseconds.
- **Where**: **Wherever the cursor is**, or **At a fixed point** with X / Y.
- **Stop**: **Only when I stop it**, **After a number of clicks**, **After a length of time**.
- **Only click while…**: **a window with this in its title is in front**.

## Error handling

A step that fails (a Detect that never finds it) takes one of these routes, in order:

1. If its red **⚠ error** output is wired, the script follows that wire.
2. Otherwise **Error handling…** decides: **Retry attempts**, **Delay between (s)**, then **If it still fails**: **Stop the whole run**, **Skip & continue**, or **Jump to a named node** (**Recovery node name**).

## Node settings

**Node settings** in the footer changes one setting across the whole script, or only the selected nodes: **Delay before**, **Wait duration**, **Give up looking after**, **Image match confidence**, **Error handling**. Tick a row to apply it; unticked rows are untouched. Press **Apply**.
