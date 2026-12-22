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
export PATINA_DEPOT_PUBLIC_URL=https://192.168.1.20:8787   # the address launchers use
export PATINA_DEPOT_GAMES=/srv/games                      # your games, mounted read-only
docker compose up -d                                      # from Docker Hub; add --build to build this checkout
docker compose exec depot patina-depot owner set <name>   # type the owner password
```

Open `https://<address>:8787/` and sign in. The certificate is self-signed: launchers pin it through the link you send them, and your browser asks you to accept it once. Put games in the platform and format folders the launcher uses (`pc/native/<game>`, `ps2/iso/<game>`), or upload them on the admin page's Imports screen, which unpacks zip and 7z archives into the `depot-import` volume. Then add people and send each of them a key link from the admin page.

### Keys for metadata, achievements and mods

Set these once on the server, and the launchers you link need no keys of their own. Each is optional. The Depot makes the requests; launchers never see a key.

| Service | Variables | Get it from |
| --- | --- | --- |
| IGDB | `PATINA_DEPOT_IGDB_CLIENT_ID`, `PATINA_DEPOT_IGDB_CLIENT_SECRET` | dev.twitch.tv/console/apps |
| SteamGridDB | `PATINA_DEPOT_STEAMGRIDDB_API_KEY` | steamgriddb.com/profile/preferences/api |
| Steam | `PATINA_DEPOT_STEAM_API_KEY` | steamcommunity.com/dev/apikey |
| RetroAchievements | `PATINA_DEPOT_RETROACHIEVEMENTS_API_KEY` | retroachievements.org/settings |
| mod.io | `PATINA_DEPOT_MODIO_API_KEY` | mod.io/me/access |

`compose.yaml` passes them from the host environment. Steam shows the owner of a key their own private game details, so people you link could look those up.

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

The Depot reads its configuration from the environment. `.env.example` lists every variable.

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
