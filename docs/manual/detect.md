# Detect: image, text and pixel

Back to the [manual home](README.md) · see also [Advanced node builder](advanced-node-builder.md).

A **Detect** node is what makes Macronaut react to the screen. Instead of clicking a fixed spot, it looks for something, waits until it shows up, and (if you ask) clicks it where it actually is.

Add one with **Detect** in **ADD NODE**, then pick **Image**, **Text** or **Pixel** at the top of the editor.

Every Detect node has two outputs on the canvas:

- the plain output: it found the thing, carry on;
- **⚠ error**: it gave up. Wire this to something sensible (an **End**, or back to a **Loop**). If you leave it unwired, the node's **Error handling…** decides; by default the run stops.

Each Detect editor has three cards: **What to look for**, **How long to wait** and **When found**.

## Image

Finds a picture on screen.

1. **Capture…** drag a box around the button or icon you want. Or **Browse…** to pick a PNG, JPEG or BMP you already have. A small, distinctive crop works far better than a large one with a changing background.
2. **Search area**: **Whole screen** (all monitors), or **Select region…** to drag a box. A smaller area is faster, and it avoids matching the same icon somewhere you did not mean.
3. **Match confidence**: how close the match has to be, from 0.1 to 1.0. The default is 0.8. Lower it if the script stops matching on another screen; raise it if it matches the wrong thing.
4. **Test match**: grabs the screen now and tells you how well your image matches, using the same search area.
5. **Give up after**: seconds to keep looking. **∞ (no timeout)** (0) waits as long as it takes.
6. **When found**: tick **Click the image when it appears** to click it. Choose **Button** and **Double-click**. Click the preview image to choose where on the picture the click lands (the centre by default).

How it matches:

- It tries the picture at several sizes, from half to double, so a picture captured at one Windows display scaling or browser zoom is still found at another. The common scaling steps (100, 125, 150, 175, 200 percent) are covered, but not every pair.
- It tries colour first, then greyscale.
- A completely plain-coloured crop has nothing to match on. Capture something with an edge, text or an icon in it.
- It cannot find what is not visible: a covered or minimised window shows nothing.
- If the image file has moved or been deleted, the run log says so once, and the node simply waits and then gives up.

## Text

Reads the screen with the OCR (text recognition) built into Windows, and waits for words to appear. Nothing is sent anywhere.

- **Text**: the words to find, for example `Loading complete`. Several words must appear in order.
- **Search area**: **Whole screen** or **Select region…**. A region is both faster and more accurate; OCR struggles with small text on a big screen.
- **Matching**: **Case-sensitive**, and **Tolerate minor OCR misreads** (on by default: it still matches when OCR reads a character or two wrong, such as "Macconaut" for "Macronaut"). Untick for exact matching.
- **Min. confidence**: default 0.5.
- **Test text**: reads the screen now and reports what it matched, word by word.
- **Give up after**, **Click the text when it appears**: as for images.

Windows OCR needs a language pack. If Test text says none is installed, add one in Windows Settings (Time and language, Language and region), then try again. English is used as a fallback.

## Pixel

The cheapest check there is: has one pixel on screen turned a certain colour? Good for "is the panel open yet", "is the health bar red".

- **Position** X and Y, or **⊕ Pick pixel (3 s)**: put the pointer on the pixel and wait three seconds; X, Y and the colour fill in.
- **Colour**: `#rrggbb`.
- **± tolerance**: how far each red, green and blue value may differ (0 = exact; default 10).
- **Give up after**: seconds, or **∞ (no timeout)**.
- **Click the pixel when it matches**: clicks that spot with the left button.

## Detecting inside If / Else and Loop

You can also check the screen inside an **If / Else** (see [Advanced node builder](advanced-node-builder.md#if--else)) or a **Loop**. The choices are called **Image on screen**, **Text on screen**, **Pixel colour** and **Always**. They have the same options (**Confidence**, **Search area**, **Case sensitive**, **Fuzzy (tolerate OCR slips)**, **Colour (#hex)**, **Tolerance**), with **Wait up to** for the time to look. In an If / Else, running out of time counts as **✗ false**.

## Setting a time limit for a whole script at once

**Overall settings** (footer) has **Give up looking after** and **Image match confidence** rows that change every Detect and every image/text check in one go.

## Tips

- Capture the button in the state you want clicked: dark theme, hover and disabled states look different.
- Put a Detect inside a **Loop** to keep watching, as the library example **Example - react to the screen** does: it looks for the word "Done" for two minutes and stops when it sees it.
- Slow to find an image that is not there? Set a **Search area**.
