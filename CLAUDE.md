# patina-depot

This repository is the self-hosted Depot. The project rules, shared code and docs are in `shared/`, a submodule of the `patina` repository; paths they name without a repository are relative to it.

@shared/CLAUDE.md

Run it: `PATINA_DEPOT_BIND_ADDR=127.0.0.1:8787 PATINA_DEPOT_DATA_DIR=$PWD/target/depot-data cargo run -p patina-provider` (owner: `... -- owner set <name>`). Query data: `scripts/sqlx-prepare.sh`. An API change also updates `shared/docs/provider-api.md`.
