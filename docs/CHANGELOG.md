# Changelog

All notable changes to this project are documented in this file. The format
follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and the
project uses [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [2.5.4] - 2026-12-13

- The auto-clicker now starts tucked away for everyone
- Old example scripts are cleaned up

## [2.5.3] - 2026-12-13

- Bug fixes and improvements, thanks to your feedback
- The switch between the auto-clicker and the script builder is now seamless
- A feedback window
- A new and improved appearance

## [2.5.2] - 2026-12-10

Fixes from the first days of 2.5.

## [2.5.1] - 2026-12-10

Fixes from the first days of 2.5.

## [2.5.0] - 2026-12-06

Rebuilt from the ground up in Rust: new look, new feel.

### Changed

- Macronaut is one 17 MB program written in Rust; nothing else needs to be
  installed. The canvas, themes, hotkeys, tray icon, recorder and screen
  checks work as before.
- Scripts are moved to the new format on the first start, without a
  question; the originals stay in `scripts-2.x-originals` in the Macronaut
  folder. Settings, statistics and hotkeys carry over.
- The quick auto-clicker is a panel under the list of steps instead of a
  separate Basic view.
- Themes: Cosmic, Graphite and the new Ember, each in a Deep and a Soft
  shade. Mission Control and Daylight are gone; copies that used them open
  in Cosmic.

### Added

- Three examples in the library: Auto-clicker, Idle movement and Star
  Macronaut, a tour that stars the project on GitHub by reading the screen.
- A one-time hint that scrolling zooms the canvas.
- The window remembers its place and size.
- An installer that updates an installed 2.3.x in place.

### Notes

- 2.3.x cannot read converted scripts; to go back, copy the originals from
  `scripts-2.x-originals` into `scripts`.
- The anonymous usage count (one small download a day, no ID) can be turned
  off in Settings, Privacy.
- If the Star Macronaut example fails, its run log is sent as a crash report
  so it can be fixed; turning crash reports off stops that.
- Still unsigned: SmartScreen warns on first run.
