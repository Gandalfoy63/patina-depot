# Workflow, versions, commits

## Speed contract (do not reintroduce)

No per-commit version bump or changelog. No docs page per feature, code map, `llms.txt` or link checkers. No vendored vendor docs: read docs.rs for the pinned version. No duplication scanner, markdown linter or Semgrep in the inner loop. No hard function length limit. No five-width screenshot matrix. ADRs only for "ask first" decisions. No tests for UI layout or glue code.

Bring back changelog, release versioning and Semgrep in CI at the first public release or when a Depot is exposed to people other than its owner.

## Versions and commits

- SemVer in `[workspace.package] version` of the root `Cargo.toml`, shared by every crate and read by Tauri. Bump at release, tag `vX.Y.Z`.
- Conventional Commits: `feat(discover): add arrivals row`. Imperative, lowercase, 72 characters max. Body only when the why is not obvious.
- Commit after each working step. One logical change per commit; a feature, its tests and its migration go together.

## Definition of done

1. Read the relevant code and `docs/architecture.md`.
2. Build it. Write tests for the expensive parts (see `rust.md`).
3. Run `cargo fmt`, `cargo clippy`, `cargo test`, `pnpm lint`. Fix what they report.
4. Update `docs/provider-api.md` or `docs/architecture.md` when the change touches them.
5. Commit.
6. Report in five lines or fewer: what changed, what you verified and how, what you did not verify, what is open.

Done means it builds, checks pass, it works in the running app (or you say you did not launch it), no secret or placeholder is in the diff, and every view has loading, empty, error and success states.

## Docs

`README.md`, `docs/architecture.md`, `docs/provider-api.md`, `docs/decisions.md` only. Plain Markdown, no emojis, no em or en dashes in docs, UI copy or commits.
