# Patina Depot

The self-hosted server of [Patina](https://github.com/Gandalfoy63/patina): it hosts your game collection and its dependencies (firmware, BIOS, runtimes) for the launchers and phones you link to it. The image also serves the admin page and the project website.

## Run it with Docker

```sh
export PATINA_DEPOT_PUBLIC_URL=https://192.168.1.20:8787   # the address launchers use
export PATINA_DEPOT_GAMES=/srv/games                      # your games, mounted read-only
docker compose up -d                                      # from Docker Hub; add --build to build this checkout
docker compose exec depot patina-depot owner set <name>   # type the owner password
```

Open `https://<address>:8787/admin/` and sign in; the root address shows the project website. The certificate is self-signed: launchers pin it through the link you send them, and your browser asks you to accept it once. Put games in the platform and format folders the launcher uses (`pc/native/<game>`, `ps2/iso/<game>`), or upload them on the admin page's Imports screen, which unpacks zip and 7z archives into the `depot-import` volume. Then add people and send each of them a key link from the admin page.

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
