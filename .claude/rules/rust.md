---
paths:
  - "crates/**/*.rs"
---

# Rust

## Universal

- Readable beats clever: a Rust developer understands any function in a minute, or split it.
- Full-word names, booleans as questions (`is_installed`), functions start with a verb.
- Guard clauses and early returns. No combinator chains doing five things.
- Named constants, never magic numbers. Comments say why, never what. No commented-out code. `TODO` only with a reason.
- Search the codebase before writing a helper or type. One concept, one name, one implementation.
- No trait with one implementation unless it is a platform adapter (`LibrarySource`, emulators) or a test seam.
- Never swallow an error. Every external call (HTTP, file, process, torrent client) has a timeout and a defined failure.
- No `todo!()`, `unimplemented!()`, fake return values or mock data in production paths.

## Rust specifics

- Stable Rust pinned in `rust-toolchain.toml`, edition 2024. `cargo fmt` and `cargo clippy --workspace --all-targets -- -D warnings` clean before commit.
- `thiserror` in libraries; `anyhow` only at binary entry points and Tauri command boundaries. Errors that reach the UI are typed, serializable, and say what the user can do.
- `tokio`. Never block the runtime: hashing, extraction and directory scans go to `spawn_blocking` or a worker.
- `unsafe` only with a comment proving it is sound.
- Launcher and Depot shared types live once in `crates/core`, with `serde`. TypeScript types are generated from them with `ts-rs`.
- `sqlx` with compile-checked queries; migrations in `migrations/`, never edit a committed one.
- Paths with `PathBuf`, `camino` where UTF-8 matters, never string concatenation. Must work on Windows and Linux.
- `tracing`. Never log keys, tokens, or full home-directory paths at `info`.
- Never add a crate from memory: check crates.io (publisher, downloads, last release) and docs.rs for the pinned version.

## Tests (ship with the code)

File type and platform detection, Depot build and version detection, recommendation scoring, library importers (real sample files as fixtures, no copyrighted game files), download resume and checksums, Depot auth and request lifecycle. Depot integration tests run against a real SQLite database, not mocks. Never weaken, skip or delete a test to make it pass.
