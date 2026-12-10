# Privacy

Back to the [manual home](README.md).

Macronaut listens to your keyboard and mouse input in order to do its job (recording, hotkeys), so this page says plainly what leaves your computer. The summary: nothing you record, type, click or see is ever transmitted. There is no account, no advertising and no tracking. Three things reach the network: an update check, an anonymous count of how many copies are in use, and crash reports, which ask you first.

## What never leaves your computer

- Your scripts, recordings and their names. They are plain `.json` files in `%USERPROFILE%\.macronaut` that you can read, copy and delete.
- Your keystrokes and mouse movements, while recording, replaying or at any other time.
- Screenshots, screen contents, and the pictures your Detect steps use.
- Text read by the text step. It uses the OCR built into Windows, not a cloud service.
- Your settings, your clipboard, and the names of the programs you use it with.

## What uses the network

### 1. The update check

Macronaut asks GitHub whether a newer release exists, by fetching one small file from the public releases page. The request contains nothing about you; it is the same request your browser makes when you open that page. As with any website, GitHub can see the IP address it came from.

You can turn it off: **Settings & Stats**, **Updates**, untick **Check for updates automatically**. Then Macronaut never contacts the network on its own (the usage count below stops too).

### 2. The anonymous usage count

Once a day (and once a week) Macronaut sends one short request to a private counter the maintainer runs on Google Apps Script. The request names only the event, `day` or `week`, and the counter adds one to that total; only the maintainer can see the totals. The welcome window and the "What do you use Macronaut for?" question are counted the same way, once per copy each. The request carries no ID and nothing about you or your computer. As with any website, Google can see the IP address it came from; the counter itself neither sees nor stores it. If it fails, nothing is retried until the next start.

Turn it off in **Settings & Stats**, **Privacy**, untick **Count this copy anonymously**. It is also off whenever the automatic update check is off.

### 3. Crash reports (only if you say yes)

If Macronaut crashes, it writes a report to your disk. It is not sent then. The next time it starts, it asks you once (**Help fix crashes?**), with a button, **See what would be sent**, to read the exact report first. Choose **Yes, send reports** or **No thanks**. If you say no, the waiting reports are deleted and you are not asked again. You can change your mind later in **Settings & Stats**, **Privacy**, **Send a report when Macronaut crashes**. **View pending reports** shows what is waiting.

A report contains:

- the error and where in the code it happened;
- the Macronaut version, and whether it was the .exe;
- your Windows version and processor type;
- which kind of step was running (a click, a wait, a detect), which input mode was in use, and a short trail of the last few such events.

A report never contains your scripts, your keystrokes, mouse positions, clipboard or screen contents, your name or e-mail.

Your Windows account name often shows up in file paths. Macronaut replaces your home folder with `%HOME%` and your account name with `%USER%` before the report is written to disk, so the unredacted version is never stored, let alone sent. That is text substitution, so it cannot promise to catch every form of a name. This is why you can read each report before it goes.

**One exception: the Star Macronaut example.** When you run the built-in **Star Macronaut** example from the welcome window and it fails, Macronaut sends the end of that run's log (what the example's own steps did, with your home folder and account name taken out), so the example can be fixed. It does this without asking first, unless you have turned crash reports off: if you answered **No thanks**, or unticked **Send a report when Macronaut crashes**, nothing is sent. Your own scripts' runs are never sent.

## This manual and the website

The Macronaut website is static pages: no cookies, no analytics, no tracking pixels.

## Your rights

Under privacy laws such as the GDPR you can ask what is held about you, or have it removed. In practice, nothing is held unless a crash report or a Star Macronaut run log was sent. If you sent one and want it removed, open an issue on the [GitHub issues page](https://github.com/gtjevptje/Macronaut/issues) with roughly when it was sent.

## Check it yourself

The source is public. The parts this page talks about are small: the code that writes and redacts reports, the code that sends them, the dialog that asks you, the update address and the usage counter.
