# Contributing

Macronaut is a Windows auto-clicker and visual macro recorder with a node
editor. This repository is its Rust implementation.

## Building

The Cargo workspace is `crates/`:

```
cd crates
cargo build --release
cargo test --workspace
```

The exe lands in `crates/target/release/Macronaut.exe`. The minimum
supported Rust version is in `crates/Cargo.toml` (`rust-version`).
Windows is the only supported target.

## Layout

A Cargo workspace of small crates, each with one job:

| Crate | Job |
|---|---|
| `crates/macronaut-core` | Script format, interpreter, converter for 2.x scripts. Pure: no mouse, keyboard or screen. |
| `crates/macronaut-engine` | Runs a script's steps against `Input`, `Screen` and `Clock` traits. No Windows calls. |
| `crates/macronaut-app` | The egui application (`Macronaut.exe`). |

`crates/macronaut-app/theme.toml` holds every colour and every canvas number. The app reads
it at compile time; nothing about the look is decided in code.

## Code standard

- `cargo fmt --all -- --check` and
  `cargo clippy --workspace --all-targets -- -D warnings` are clean. The lint
  set lives in the workspace `[lints]` table; no blanket `#[allow]`.
- No `unwrap`, `expect` or `panic!` outside tests. A proven invariant may
  keep one, with a comment that states the proof.
- Errors are `thiserror` enums in the libraries and `anyhow` in the app only.
- `unsafe` lives only in the Windows FFI crate, each block under a
  `// SAFETY:` comment. Every other crate has `#![forbid(unsafe_code)]`.
  Windows calls go through Microsoft's `windows` crate.
- Public items are documented. Logging goes through `tracing`, never
  `println!`.
- Unit tests sit beside the code, integration tests in `tests/`. The engine
  is tested without a screen: tests use recording fakes and never send real
  input.
- Comments say why, not what. No history notes, no emoji, no TODOs in a
  release.
- Dependencies are well-known, maintained crates. `cargo deny check` passes
  (`cargo deny --config ../.github/deny.toml check` in `crates/`: licences compatible with
  GPL-3.0-or-later, advisories, sources).
- Every source file starts with
  `// SPDX-License-Identifier: GPL-3.0-or-later`.

## Commits

[Conventional Commits](https://www.conventionalcommits.org/):
`feat(core): …`, `fix(app): …`, `test(engine): …`, `docs: …`, `ci: …`,
`chore: …`. One logical change per commit.

## Licence

By contributing you agree that your contribution is licensed under
GPL-3.0-or-later.
