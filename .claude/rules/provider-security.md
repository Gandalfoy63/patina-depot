---
paths:
  - "crates/provider/**"
  - "**/compose*.yaml"
  - "**/Dockerfile*"
  - "**/.env.example"
---

# Depot security and secrets (never relaxed)

The Depot hands out files. Treat it as exposed to the internet even at home, in every access mode.

## Depot

- Every request is authenticated. Client keys are UUIDv4 bearer tokens in the `Authorization` header, over HTTPS only. Store only the SHA-256 hash. Keys are per device or user, revocable, with a label and last-seen date.
- Authorization on every object: a key sees only the games and dependencies its owner allowed.
- Validate every input on the server. Uploads are untrusted: reject `..`, absolute paths and symlinks escaping the target on extraction, cap total extracted size, never execute anything from an upload.
- Rate-limit authentication and downloads.
- Downloads support HTTP ranges and publish a BLAKE3 or SHA-256 checksum per file, verified by the launcher.
- Error responses never expose paths, SQL or stack traces: use `ApiErrorBody` from `crates/core`.
- The admin UI has its own login, separate from client keys, with CSRF protection.
- Third-party credentials (qBittorrent, Questarr, IGDB, SteamGridDB, Discord bot token and OAuth secret) come from config, never from the database in plain text, never sent to clients.

## Config and secrets

- One config module per binary reads the environment, validates it at startup, and stops with the names of missing or invalid variables, never their values.
- `.env.example` lists every variable with a comment and a fake value. `.env` is never committed and never created by the agent.
- Container secrets come from Docker secrets or host environment, never baked into the image.
- Launcher secrets (Depot key, store tokens) go in the OS keychain through `keyring`, never in a config file.
- Agent: never read, print, create or edit `.env`, `.env.*` (except `.env.example`), key files or credential files. Never run `env`, `printenv`, `docker inspect` or `docker compose config`. If a secret appears in output, stop, say where without quoting it, and tell the user to rotate it.
