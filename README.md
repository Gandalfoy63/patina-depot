<div align="center">

<img src="https://raw.githubusercontent.com/Gandalfoy63/patina/main/brand/intro/full.gif" alt="Patina Depot" width="360">

### Your game collection, on your own server.

[![Docker pulls](https://img.shields.io/docker/pulls/gandasdevstudio/patina-depot?style=flat-square&labelColor=16202c&color=63bdf5)](https://hub.docker.com/r/gandasdevstudio/patina-depot) [![CI](https://img.shields.io/github/actions/workflow/status/Gandalfoy63/patina-depot/ci.yml?branch=main&label=checks&style=flat-square&labelColor=16202c)](https://github.com/Gandalfoy63/patina-depot/actions) [![Licence: GPL-3.0](https://img.shields.io/badge/licence-GPL--3.0-63bdf5?style=flat-square&labelColor=16202c)](LICENSE)

[Patina home](https://github.com/Gandalfoy63/patina) &nbsp;|&nbsp; [Launcher](https://github.com/Gandalfoy63/patina-launcher) &nbsp;|&nbsp; [Depot](https://github.com/Gandalfoy63/patina-depot) &nbsp;|&nbsp; [Companion](https://github.com/Gandalfoy63/patina-companion)

</div>

# Patina Depot

The self-hosted server of [Patina](https://github.com/Gandalfoy63/patina): it hosts your game collection and its dependencies (firmware, BIOS, runtimes) for the launchers and phones you link to it. The image also serves its admin page.

## Run it with Docker

```sh
export PATINA_DEPOT_GAMES=/srv/games                      # your games, mounted read-only
docker compose up -d                                      # from Docker Hub; add --build to build this checkout
docker compose exec depot patina-depot owner set <name>   # type the owner password
```

Open `https://<address>:8787/` and sign in. The certificate is self-signed: launchers pin it through the link you send them, and your browser asks you to accept it once.

The dashboard then lists what is left to do:

1. **Public address**: in Settings, type the address other devices use, such as `https://192.168.1.20:8787`. It goes into every invite link.
2. **Games**: put them in the platform and format folders the launcher uses (`pc/native/<game>`, `ps2/iso/<game>`), or upload them on the Imports screen, which unpacks zip, 7z and RAR archives. Settings, Imports and downloads can also name a folder for released games, one for tools, and the folder where qBittorrent puts finished downloads: games the Depot recognises there go into the library by themselves.
   To bring in a whole disk or share, mount the folder that holds your shares once (see `/shares` in `compose.yaml`), then add folders of it on the Import from a disk screen. The Depot looks through each one by itself, moves every game it knows for certain to the right folder, and keeps doing so for what is added later. What it is not sure of waits as a short list of questions. Console backups, memory card folders, keys, saves, films and unfinished files are left alone. Every move is in a history and can be undone.
3. **Backups**: mount another disk in `compose.yaml`, then choose the folder in Settings.
4. **People**: add each person and send them their key link.
5. **Services**, all optional: metadata, artwork, achievements, mods, prices, downloads and Discord.

### Settings

Everything is in the admin page under Settings: addresses, folders, backups, and the keys of outside services, with steps to get each key and a button to test it. The launchers you link need no keys of their own. The Depot makes the requests; launchers never see a key. Changes apply when you press **Restart the Depot**, which works with and without Docker.

Secrets are encrypted in the database and never shown again. The key that opens them is `settings.key` in the data folder. It is not in backups: keep a copy somewhere safe, or type the secrets again after restoring on another machine. [The decision record](https://github.com/Gandalfoy63/patina/blob/main/docs/decisions.md) says what this protects against.

Steam shows the owner of a key their own private game details, so people you link could look those up.

### Something does not work

Open Diagnostics in the admin page. It checks folders, disks, backups, the public address, the clock and every service, and says how to fix what it finds. **Copy report** gives a text without secrets or names, to paste when you ask for help.

If a setting keeps you out of the page, forget it from the server, then restart:

```sh
docker compose exec depot patina-depot settings reset trusted_proxy   # one setting, or access_mode
docker compose exec depot patina-depot settings reset                 # every saved setting
docker compose restart depot
```

Behind a reverse proxy, Settings, Access shows the address your proxy really uses, once it has sent the Depot a request. Pick that one.

A changed access mode or trusted proxy also goes back by itself when you do not open the admin page within 10 minutes of the restart.

### Environment variables

For servers managed by scripts, every setting can come from the environment or, for secrets, from a Docker secret file. `.env.example` lists the variables, and `compose.yaml` passes the common ones. A value saved in the page wins over its variable; removing it in the page goes back to the variable. The listening address, data folder, TLS files and settings key file are set this way only.

The container runs as a non-root user with a read-only root file system; the database and certificate live in the `depot-data` volume. Never put secrets in `compose.yaml`: TLS files for public mode come from Docker secrets (`PATINA_DEPOT_TLS_CERT_FILE`, `PATINA_DEPOT_TLS_KEY_FILE`).

## Build and run from source

Clone it with its shared code, the [patina](https://github.com/Gandalfoy63/patina) repository, which sits in `shared/`:

```sh
git clone --recurse-submodules https://github.com/Gandalfoy63/patina-depot.git
cd patina-depot
pnpm install
git config core.hooksPath .githooks   # gitleaks pre-commit hook
```

```sh
pnpm --filter @patina/depot-admin build
PATINA_DEPOT_BIND_ADDR=127.0.0.1:8787 PATINA_DEPOT_DATA_DIR=$PWD/target/depot-data \
  PATINA_DEPOT_ADMIN_DIR=$PWD/apps/depot-admin/dist cargo run -p patina-provider
```

Set the owner password with `cargo run -p patina-provider -- owner set <name>` and the same `PATINA_DEPOT_DATA_DIR`. Everything else is in the admin page.

## Releases

Set the version in the root `Cargo.toml`, tag it `vX.Y.Z` and publish a GitHub release for the tag. The release workflow pushes the image to `ghcr.io/<owner>/patina-depot`, and to Docker Hub when the repository variable `DOCKERHUB_USERNAME` and the secret `DOCKERHUB_TOKEN` are set, with its version and the `beta` tag, plus `stable` and `latest` for a version without a suffix.

The endpoints are in [the API reference](https://github.com/Gandalfoy63/patina/blob/main/docs/provider-api.md).

## Changing shared code

Edit and commit inside `shared/` (a normal checkout of `patina`), push it, then commit the new `shared` revision here. `git submodule update --init` brings a checkout back to the revision this repository expects.

## Checks

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo deny check
pnpm lint
```

## Licence

GPL-3.0-only, see [LICENSE](LICENSE).
