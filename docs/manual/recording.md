# Recording

Back to the [manual home](README.md).

Recording turns what you do with the mouse and keyboard into steps you can edit.

## Record

1. Start recording:
   - on **Basic**, press the round **●** next to **Script**;
   - in **Advanced**, press **⏺ Record** (top right).
2. Do the task once, normally.
3. Stop with **F8** or **Esc**. The button changes to **⏹ Stop** while recording, so you can press that too.

The steps appear on the canvas in Advanced, wired after the Start node, one node per action. While recording, the normal start/stop hotkey is paused so the F8 that stops the recording cannot also start playback.

The recording is **not saved to disk automatically.** Use **Save** in Advanced (see [Library and scripts](library-and-scripts.md)). If Macronaut closes with a script that was never saved, it offers to open it again next time (**Unsaved script**, **Open it again?**).

## What gets recorded

- **Clicks**: button (including the Back and Forward side buttons) and position. Two quick clicks in the same spot become one double-click. A button held for about a third of a second or more becomes a hold.
- **Drags**: a press, a move and a release somewhere else is recorded as a **Drag**, not as a click.
- **Scrolling**: wheel notches, with the speed you scrolled at.
- **Keys and chords**: Ctrl+C and friends. A key held for about 0.3 seconds or longer is recorded as a hold, which is what games with walk and sprint keys need.
- **Hovers**: if you rest the pointer on something for about 0.4 seconds, it is recorded as a **Move**. That is what opens menus that open on hover, so the replay is not clicking a menu that never opened.
- **Waits**: the pauses between your actions are kept as delays.

The stop key itself (F8 or Esc) and the click that presses the **⏹ Stop** button are not recorded.

## After recording

A recording replays positions and timings. That is fragile: if a window opens somewhere else, the click misses. So:

- Open the script in Advanced and fix single steps. Double-click a node to change it; delete the steps you did not mean to record; shorten waits that were only you hesitating.
- Replace a fragile click with a [Detect](detect.md) step, so Macronaut finds the button where it actually is.
- Use **Overall settings** to change delays or timeouts across the whole script.

## Replay speed

The **Speed** control under the canvas runs the script faster or slower (from 0.1× to 50×; quick buttons for 0.5×, 1×, 2× and 5×).

## Tips

- Close other windows and notifications first. A pop-up during recording becomes part of the script.
- Click a little slower than usual; the recording keeps your timing.
- A game may ignore replayed input. See [Input modes](input-modes.md).
